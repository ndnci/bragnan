//! Settings of the instance from the chat (ADR-0111): `find_settings` lists those the person's role
//! covers, and `change_instance_setting` changes the ones their screen changes without a password, a key
//! or a check with another service. It is asked every time, in the person's words, whatever the mode:
//! only their answer changes the instance. The others are proposed on a card ([`super::propose`],
//! ADR-0140), which anyone may send to the administrators, or given with the address of their screen.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::access::Capabilities;
use bragnan_core::app_links;
use bragnan_core::error::Error;
use bragnan_core::layouts;
use bragnan_db::{db_err, sqlx};
use bragnan_notify::text;
use bragnan_providers::BoxFuture;
use bragnan_settings::{Accept, Environment, Field, Group, Kind, Source, Stored, UNITS, Unit, Values, texts};
use serde_json::{Value, json};

use super::propose::PROPOSE;
use super::{Effect, Refusal, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::lookup;

pub const CHANGE: &str = "change_instance_setting";
/// Settings described in one answer.
const MOST: usize = 8;

/// The section of Administration that shows a setting (`OPTION_CARDS` in the web app).
pub fn section(unit: &Unit) -> &'static str {
    match unit.group {
        Group::Services => "services",
        Group::SignIn if matches!(unit.id, "sign_in_tries" | "robot_check") => "signInProtection",
        Group::SignIn => "signOn",
        Group::Messaging => "chatApps",
        Group::Limits if unit.id == "backups" => "server",
        Group::Limits if unit.id == "server_terminal_code" => "terminal",
        Group::Limits
            if unit.id.starts_with("sandbox_")
                || matches!(
                    unit.id,
                    "browser_engine" | "helpers_browser" | "own_browser" | "browser_camouflage"
                ) =>
        {
            "instance"
        }
        Group::Limits => "retention",
        Group::Network if matches!(unit.id, "update_channel" | "auto_updates" | "install_count") => "updates",
        Group::Network => "network",
        Group::Models if matches!(unit.id, "wake_phrase" | "dictation") => "voices",
        Group::Models => "providers",
        Group::Features if unit.feature().is_some() => "features",
        Group::Features => "instance",
    }
}

fn path(unit: &Unit) -> &'static str {
    app_links::section(section(unit)).unwrap_or("/admin")
}

pub(crate) fn accepts(field: &Field) -> String {
    match field.kind {
        Kind::Text => "text".into(),
        Kind::Secret => "a key".into(),
        Kind::Toggle => "true or false".into(),
        Kind::Choice(of) => of.join(", "),
        Kind::Layout => format!("{}, or one made on its screen", layouts::LAYOUTS.join(", ")),
        Kind::Number { min, max, zero } => {
            format!("{min} to {max}{}", if zero { ", or 0 for no limit" } else { "" })
        }
        Kind::Decimal { min, max } => format!("{} to {}", min as f64 / 10.0, max as f64 / 10.0),
        Kind::List => "a list separated by commas".into(),
        Kind::Long => "a text of many lines, pasted on its screen".into(),
    }
}

/// The settings `found`, for the model, and how each is changed: with their
/// values when the role covers them, and only what they accept otherwise. Each with how well it fits.
pub async fn describe(
    environment: &Environment,
    ctx: &ToolCtx,
    has: Capabilities,
    found: Vec<(usize, &'static Unit)>,
) -> Result<Vec<(usize, String)>, Error> {
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let stored = bragnan_settings::load(ctx.db.system(), &ctx.envelope).await?;
    Ok(found
        .into_iter()
        .map(|(fits, unit)| {
            let covered = has.has(unit.capability());
            let fields: Vec<String> = unit
                .fields
                .iter()
                .map(|f| {
                    let now = match f.kind {
                        _ if !covered => return format!("{} accepts {}", f.name, accepts(f)),
                        Kind::Secret => "never shown".to_owned(),
                        Kind::Long => match environment.value(unit, f, &stored) {
                            Some(_) => "given".to_owned(),
                            None => "empty".to_owned(),
                        },
                        _ => environment
                            .value(unit, f, &stored)
                            .unwrap_or_else(|| "empty (it follows the server or its default)".into()),
                    };
                    format!("{} is {now} (accepts {})", f.name, accepts(f))
                })
                .collect();
            let how = if environment.editable(unit).is_err() {
                "set by whoever runs the server, not changed here".to_owned()
            } else if unit.accept() == Accept::Never {
                "changed by an administrator on its screen only".to_owned()
            } else if !covered {
                format!("changed by the administrators: {PROPOSE} gives the person a card to ask them")
            } else if unit.from_chat() {
                format!("changed with {CHANGE} when they ask for it, or proposed with {PROPOSE}")
            } else {
                format!("proposed with {PROPOSE} (the person types any key), or changed on its screen")
            };
            let screen = if covered {
                format!(" [Its screen]({}).", path(unit))
            } else {
                String::new()
            };
            let line = format!(
                "- {}: {}, for everyone here. {} {}{}. It is {how}.{screen}",
                unit.id,
                texts::name("en", unit),
                texts::about(unit),
                fields.join("; "),
                texts::example(unit).map_or_else(String::new, |e| format!(", for example `{e}`")),
            );
            (fits, line)
        })
        .collect())
}

/// The settings of the instance that `query` names, each with how well it fits.
pub fn find(query: &str) -> Vec<(usize, &'static Unit)> {
    lookup::best(UNITS, query, MOST, text)
}

/// The name of a setting, and what is said about it.
pub fn text(u: &'static Unit) -> (String, String) {
    let fields = u.fields.iter().filter_map(|f| texts::field("en", u, f));
    (
        format!("{} {}", u.id.replace('_', " "), texts::name("en", u)),
        std::iter::once(texts::about(u))
            .chain(fields)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// The ids of the settings a role covers.
pub fn names(has: Capabilities) -> Vec<&'static str> {
    UNITS
        .iter()
        .filter(|u| has.has(u.capability()))
        .map(|u| u.id)
        .collect()
}

pub fn tool(environment: Environment) -> Arc<dyn Tool> {
    Arc::new(ChangeInstanceSetting { environment })
}

struct ChangeInstanceSetting {
    environment: Environment,
}

static DEF: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CHANGE,
    title: "Change a setting of the instance",
    description: "Changes a setting that applies to everyone on this Bragnan, found with find_settings, when \
                  an administrator asks for it: largest file, space per person, trash, sign-in \
                  duration, limits of a request, deep research, model retries, learning. They approve \
                  it each time. Never one you were not asked to change.",
    parameters: json!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "maxLength": 64, "description": "The setting's id from find_settings" },
            "values": {
                "type": "object",
                "description": "The fields to change, by name; null puts one back to its default. The others stay as they are.",
                "minProperties": 1,
                "additionalProperties": { "type": ["string", "number", "boolean", "null"] }
            }
        },
        "required": ["id", "values"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Critical,
    timeout: Duration::from_secs(20),
    internal: false,
    core: false,
});

/// A change that can be made: what it is about, and what will be saved.
struct Change {
    unit: &'static Unit,
    before: Stored,
    values: Values,
}

fn refused(summary: &'static str, told: String) -> Refusal {
    Refusal { summary, told }
}

/// What was asked, as the screen would send it.
pub(crate) fn typed(field: &Field, value: &Value) -> Option<String> {
    match (value, field.kind) {
        (Value::Null, _) => None,
        (Value::Bool(b), Kind::Choice(of)) if of.contains(&"on") => {
            Some(if *b { "on" } else { "off" }.into())
        }
        (Value::String(s), _) => Some(s.clone()),
        (other, _) => Some(other.to_string()),
    }
}

impl ChangeInstanceSetting {
    /// Checks everything the screen checks. An error says why nothing is put to the person.
    async fn prepare(&self, ctx: &ToolCtx, args: &Value) -> Result<Change, Refusal> {
        let failed = |e: Error| refused("The setting could not be read.", e.message);
        let id = args["id"].as_str().unwrap_or_default();
        let Some(unit) = bragnan_settings::catalog::unit(id) else {
            return Err(refused(
                "There is no such setting.",
                format!("There is no setting “{id}” of the instance: look for it with find_settings."),
            ));
        };
        let mut tx = ctx.db.scoped(ctx.scope).await.map_err(failed)?;
        let allowed = bragnan_db::can(&mut tx, unit.capability())
            .await
            .map_err(failed)?;
        tx.commit().await.map_err(|e| failed(db_err(e)))?;
        if !allowed {
            return Err(refused(
                "Only administrators can change this.",
                format!(
                    "This applies to everyone, and the person's role does not cover it: {PROPOSE} gives them a \
                     card to ask their administrators."
                ),
            ));
        }
        if !unit.from_chat() {
            return Err(refused(
                "This is changed on its screen only.",
                format!(
                    "The person changes this one themselves: {PROPOSE} shows them a card with it filled in, or \
                     give them the link to [its screen]({}) and say what to set there. Never ask them for a \
                     key or a password.",
                    path(unit)
                ),
            ));
        }
        if self.environment.editable(unit).is_err() {
            return Err(refused(
                "Whoever runs the server sets this.",
                "This setting is fixed by whoever runs the server, and cannot be changed from the app. Tell \
                 the person."
                    .into(),
            ));
        }
        let before = bragnan_settings::load(ctx.db.system(), &ctx.envelope)
            .await
            .map_err(failed)?;
        let mut all: HashMap<String, Option<String>> = unit
            .fields
            .iter()
            .map(|f| {
                (
                    f.name.to_owned(),
                    before.value(unit.id, f.name).map(str::to_owned),
                )
            })
            .collect();
        for (name, value) in args["values"].as_object().into_iter().flatten() {
            let Some(field) = unit.field(name) else {
                let names: Vec<&str> = unit.fields.iter().map(|f| f.name).collect();
                return Err(refused(
                    "There is no such field.",
                    format!("{id} has no field “{name}”. Its fields: {}.", names.join(", ")),
                ));
            };
            all.insert(name.clone(), typed(field, value));
        }
        let wrong = |e: Error| {
            let fields: Vec<String> = unit
                .fields
                .iter()
                .filter(|f| e.fields.is_empty() || e.fields.iter().any(|x| x.field == f.name))
                .map(|f| format!("{} accepts {}", f.name, accepts(f)))
                .collect();
            refused(
                "This value is not accepted.",
                format!("This value is not accepted. {}.", fields.join("; ")),
            )
        };
        let values = bragnan_settings::read(&self.environment, unit, &all, &before).map_err(wrong)?;
        self.environment
            .checked(&before.with(unit, Some(values.clone())), unit)
            .map_err(wrong)?;
        let change = Change { unit, before, values };
        if self.changes(&change, "en").is_empty() {
            return Err(refused(
                "It is already so.",
                "The setting already has this value: nothing to change.".into(),
            ));
        }
        Ok(change)
    }

    /// Each field that changes: `Largest file: 512 → 1024`.
    fn changes(&self, c: &Change, locale: &str) -> Vec<String> {
        let after = c.before.with(c.unit, Some(c.values.clone()));
        c.unit
            .fields
            .iter()
            .filter_map(|f| {
                let was = self.environment.value(c.unit, f, &c.before);
                let will = self.environment.value(c.unit, f, &after);
                let shown = |v: Option<String>| {
                    v.map_or_else(|| "–".to_owned(), |v| texts::value(locale, c.unit, f, &v))
                };
                (was != will).then(|| {
                    let name = texts::name(locale, c.unit);
                    let of = texts::field(locale, c.unit, f).map_or(String::new(), |n| format!(", {n}"));
                    format!("{name}{of}: {} → {}", shown(was), shown(will))
                })
            })
            .collect()
    }
}

impl Tool for ChangeInstanceSetting {
    fn def(&self) -> &ToolDef {
        &DEF
    }

    fn refusal<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<Refusal>> {
        Box::pin(async move { self.prepare(ctx, args).await.err() })
    }

    fn approval_words<'a>(&'a self, ctx: &'a ToolCtx, args: &'a Value) -> BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            let change = self.prepare(ctx, args).await.ok()?;
            let mut tx = ctx.db.scoped(ctx.scope).await.ok()?;
            let locale: Option<String> = sqlx::query_scalar("SELECT locale FROM users WHERE id = app_user()")
                .fetch_optional(&mut *tx)
                .await
                .ok()?;
            tx.commit().await.ok()?;
            let locale = locale.unwrap_or_else(|| "en".into());
            Some(format!(
                "{}\n\n{}",
                text::texts(&locale).instance_setting,
                self.changes(&change, &locale).join("\n")
            ))
        })
    }

    /// Saving twice the same values changes nothing more: what is saved says whether it took effect.
    fn reconcile(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<Option<ToolOutput>, ToolError>> {
        Box::pin(async move {
            Ok(match self.prepare(&ctx, &args).await {
                Err(r) if r.summary == "It is already so." => Some(ToolOutput {
                    content: "The setting has this value.".into(),
                    summary: said!("Changed a setting of the instance."),
                    subject: None,
                }),
                _ => None,
            })
        })
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            // The approval may have waited: what was true then may not be any more.
            let change = self
                .prepare(&ctx, &args)
                .await
                .map_err(|r| ToolError::Failed(r.told))?;
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            if change.values.is_empty() {
                bragnan_settings::clear(&mut tx, ctx.scope, change.unit).await?;
            } else {
                bragnan_settings::save(&mut tx, &ctx.envelope, ctx.scope, change.unit, &change.values)
                    .await?;
            }
            tx.commit().await.map_err(db_err)?;
            let from = match self.environment.source(change.unit, &change.before) {
                Source::App => "",
                _ => " It had its default until now.",
            };
            Ok(ToolOutput {
                content: format!(
                    "Changed for everyone on this Bragnan, at once: {}.{from} To undo, set it back. [Its screen]({}).",
                    self.changes(&change, "en").join("; "),
                    path(change.unit)
                ),
                summary: said!("Changed the setting of the instance {id}.", id = change.unit.id),
                subject: Subject::new("settings", section(change.unit)),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Each setting is shown where the web app shows it.
    #[test]
    fn a_setting_is_on_the_screen_the_assistant_names() {
        let cards = include_str!("../../../../apps/web/src/lib/instanceOptions.ts");
        for unit in UNITS {
            assert!(app_links::section(section(unit)).is_some(), "{}", unit.id);
            assert!(
                cards.contains(&format!("\"{}\"", unit.id)),
                "{} is on no card",
                unit.id
            );
        }
    }

    #[test]
    fn a_setting_is_found_by_the_words_people_use() {
        let ids = |query: &str| find(query).into_iter().map(|(_, u)| u.id).collect::<Vec<_>>();
        for (query, id) in [
            ("largest file size", "max_upload"),
            ("maximum upload size limit", "max_upload"),
            ("trash", "trash"),
        ] {
            assert_eq!(ids(query).first(), Some(&id), "{query}");
        }
        assert!(ids("cloudflare").contains(&"trusted_proxies"));
        assert!(ids("").is_empty());
    }

    #[test]
    fn what_the_model_writes_becomes_what_the_screen_sends() {
        let field = |unit: &str, name: &str| {
            bragnan_settings::catalog::unit(unit)
                .unwrap()
                .field(name)
                .unwrap()
        };
        assert_eq!(
            typed(field("model_failover", "value"), &json!(false)).unwrap(),
            "off"
        );
        assert_eq!(typed(field("max_upload", "value"), &json!(1024)).unwrap(), "1024");
        assert_eq!(typed(field("max_upload", "value"), &Value::Null), None);
    }
}
