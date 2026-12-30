//! Settings from the chat (ADR-0040): `find_settings` says which settings exist, their current
//! values and where they are in the app; `change_setting` changes a comfort setting through the
//! same functions as the Settings screens. Settings that guard the account or the permissions are
//! found but never changed here (see [`crate::settings_catalog`]). Those of the instance are found too
//! ([`super::instance_settings`], ADR-0111): with their values by who may change them.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_automations::zones;
use bragnan_core::app_links;
use bragnan_core::error::ErrorKind;
use bragnan_db::db_err;
use bragnan_identity::preferences::{HEADER_ITEMS, HEADER_WORKSPACE};
use bragnan_providers::BoxFuture;
use bragnan_settings::Environment;
use bragnan_settings::catalog::{UNITS, Unit};
use serde_json::{Value, json};

use super::{
    Effect, Risk, Subject, Tool, ToolCtx, ToolDef, ToolError, ToolOutput, instance_settings, propose,
};
use crate::lookup;
use crate::settings_catalog::{self as catalog, Kind, Setting};

pub const FIND_SETTINGS: &str = "find_settings";
pub const CHANGE_SETTING: &str = "change_setting";

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(FindSettings { instance: None }), Arc::new(ChangeSetting)]
}

/// The tools that know the settings of the instance too.
pub fn of_the_instance(environment: Environment) -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(FindSettings {
            instance: Some(environment.clone()),
        }),
        instance_settings::tool(environment.clone()),
        propose::tool(environment),
    ]
}

struct FindSettings {
    instance: Option<Environment>,
}

static FIND: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: FIND_SETTINGS,
    title: "Find settings",
    description: "Lists the person's settings and preferences (appearance, language, time zone, voice, \
                  notifications, quiet hours, browser recording, permissions, sign-in...) and those of the \
                  instance (file sizes, limits, retention, proxies, services...): what each does, its \
                  current value, a link to it, and who changes it. Use it when they ask whether an option \
                  exists or want something changed, or when a setting keeps you from doing what they \
                  asked. Search with English words.",
    parameters: json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "maxLength": 200, "description": "English words, e.g. dark theme" }
        },
        "additionalProperties": false
    }),
    effect: Effect::Read,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

fn describe(s: &Setting, now: Option<&Value>) -> String {
    let (id, about, section) = (s.id, s.about, s.section);
    let place = match app_links::section(section) {
        Some(path) => format!("[{}, {section}]({path})", catalog::space(section)),
        None => format!("{} ({section})", catalog::space(section)),
    };
    let accepts = match s.kind {
        Kind::Text { max, .. } => format!("text up to {max} characters"),
        Kind::Choice { values } => values.join(", "),
        Kind::Toggle => "on or off".into(),
        Kind::Number { min, max, .. } => format!("{min} to {max}"),
        Kind::TimeZone => "an IANA time zone such as Europe/Paris".into(),
        Kind::Hours => "HH:MM-HH:MM, or off".into(),
        Kind::Shortcuts => format!(
            "the whole list, separated by commas, or none: {}, {HEADER_WORKSPACE}<name>",
            HEADER_ITEMS.join(", ")
        ),
        Kind::Page => "the name or the id of a page, from list_pages, or none".into(),
        Kind::ScreenOnly => {
            return format!("- {id}: {about} Changed only by the person, in {place}.");
        }
    };
    let now = now.map_or_else(|| "unknown".to_owned(), Value::to_string);
    format!("- {id}: {about} Now: {now}. Accepts: {accepts}. In {place}.")
}

impl Tool for FindSettings {
    fn def(&self) -> &ToolDef {
        &FIND
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let query = args["query"].as_str().unwrap_or_default();
            let mut mine = catalog::find(query);
            let mut shared = match &self.instance {
                Some(_) => instance_settings::find(query),
                None => Vec::new(),
            };
            let subject = match (mine.as_slice(), shared.len()) {
                ([(_, only)], 0) => Subject::new("settings", only.section),
                _ => None,
            };
            // What means the same in other words comes after what has the words.
            let units: &[&Unit] = if self.instance.is_some() { &ALL_UNITS } else { &[] };
            let texts: Vec<String> = catalog::CATALOG
                .iter()
                .map(catalog::text)
                .chain(units.iter().map(|u| instance_settings::text(u)))
                .map(|(name, about)| format!("{name}: {about}"))
                .collect();
            for at in lookup::by_meaning(ctx.embedder.as_deref(), query, &texts).await {
                match catalog::CATALOG.get(at) {
                    Some(s) if mine.iter().all(|(_, m)| m.id != s.id) => mine.push((0, s)),
                    Some(_) => {}
                    None => {
                        let unit = units[at - catalog::CATALOG.len()];
                        if shared.iter().all(|(_, u)| u.id != unit.id) {
                            shared.push((0, unit));
                        }
                    }
                }
            }
            let mut shown: Vec<&str> = mine.iter().map(|(_, s)| s.id).collect();
            shown.extend(shared.iter().map(|(_, u)| u.id));
            let now = catalog::snapshot(&ctx.db, ctx.scope).await?;
            let mut found: Vec<(usize, String)> = mine
                .iter()
                .map(|(fits, s)| (*fits, describe(s, now.value(s.id).as_ref())))
                .collect();
            let mut names: Vec<&str> = catalog::CATALOG.iter().map(|s| s.id).collect();
            let mut switches = false;
            if let Some(environment) = &self.instance {
                let mut tx = ctx.db.scoped(ctx.scope).await?;
                let has = bragnan_db::capabilities(&mut tx).await?;
                tx.commit().await.map_err(db_err)?;
                found.extend(instance_settings::describe(environment, &ctx, has, shared).await?);
                // One switch for each feature: a long list of its own, that `about_bragnan` tells better.
                let (features, others): (Vec<_>, Vec<_>) = instance_settings::names(has)
                    .into_iter()
                    .partition(|id| id.starts_with("feature_"));
                names.extend(others);
                switches = !features.is_empty();
            }
            names.retain(|id| !shown.contains(id));
            let mut names = names.join(", ");
            if switches {
                names.push_str(", and the switch of each feature that about_bragnan lists");
            }
            // The best first, whosever setting it is.
            found.sort_by_key(|(fits, _)| std::cmp::Reverse(*fits));
            let lines: Vec<&str> = found.iter().map(|(_, line)| line.as_str()).collect();
            let content = if lines.is_empty() {
                if lookup::names_something(query) {
                    format!("No setting has these words. All there are: {names}. {NOT_FOUND}")
                } else {
                    format!("Search for one of these to see it: {names}.")
                }
            } else {
                format!(
                    "Settings that fit, the best first (change_setting changes those of the person that accept \
                     a value; link to a screen in your answer as written here):\n{}\nThe others there are: \
                     {names}. {NOT_FOUND}",
                    lines.join("\n")
                )
            };
            Ok(ToolOutput {
                content,
                summary: said!("Looked up {n} settings.", n = lines.len()),
                subject,
            })
        })
    }
}

/// Every setting of the instance, to be found by its meaning.
static ALL_UNITS: LazyLock<Vec<&'static Unit>> = LazyLock::new(|| UNITS.iter().collect());

/// Said with every answer. A search that misses proves nothing: a model that is told so once said that Bragnan had no such
/// setting, and it had it. One that is told nothing tries other words until its request is stopped.
const NOT_FOUND: &str = "Compare what they ask with the value now: it may already allow it. When none of these is what they \
                         want, this search may have missed it: search once more, by the closest name in that list or by what \
                         the setting would be for, or look in about_bragnan. Two searches are enough: do not go on with words \
                         that mean the same. Say then that you found none and give the closest screen, never that Bragnan \
                         has none.";

struct ChangeSetting;

static CHANGE: LazyLock<ToolDef> = LazyLock::new(|| ToolDef {
    name: CHANGE_SETTING,
    title: "Change a setting",
    description: "Changes one of the person's settings found with find_settings (appearance, language, \
                  time zone, name, shortcuts at the top, voice, notifications, quiet hours, browser \
                  recording), when they ask for it. Settings that guard the account or the permissions cannot be changed here: \
                  tell the person where they are instead.",
    parameters: json!({
        "type": "object",
        "properties": {
            "id": { "type": "string", "maxLength": 64, "description": "The setting's id from find_settings" },
            "value": { "type": ["string", "number", "boolean"], "description": "The new value" },
            "move_schedules_from": { "type": "string", "maxLength": 64,
                "description": "With the setting timezone only, once the person agreed: automations and reminders that \
                                go by this IANA zone go by the new one, at the same hour of the clock" }
        },
        "required": ["id", "value"],
        "additionalProperties": false
    }),
    effect: Effect::Write,
    risk: Risk::Low,
    timeout: Duration::from_secs(10),
    internal: false,
    core: false,
});

/// What the person planned in another zone: moved when they asked for it, else said, so that they can (ADR-0227).
async fn schedules(ctx: &ToolCtx, from: Option<&str>) -> Result<String, ToolError> {
    let failed = |e: bragnan_core::Error| match e.kind {
        ErrorKind::Validation => ToolError::Invalid(e.message),
        _ => ToolError::Failed(e.message),
    };
    let now = time::OffsetDateTime::now_utc();
    let mut tx = ctx.db.scoped(ctx.scope).await.map_err(failed)?;
    let mut said = String::new();
    if let Some(from) = from {
        let moved = zones::follow(&mut tx, from, now).await.map_err(failed)?;
        said = format!(
            " {moved} automations and reminders that went by {from} go by the new zone, at the same hour."
        );
    }
    let others = zones::others(&mut tx, now).await.map_err(failed)?;
    tx.commit().await.map_err(|e| ToolError::Failed(e.to_string()))?;
    if !others.is_empty() {
        let list: Vec<String> = others
            .iter()
            .map(|z| format!("{} by {}", z.count, z.timezone))
            .collect();
        said.push_str(&format!(
            " Automations and reminders that still go by another zone: {}. If they were made before this change, ask \
             the person whether they should follow; then call this again with move_schedules_from.",
            list.join(", ")
        ));
    }
    Ok(said)
}

impl Tool for ChangeSetting {
    fn def(&self) -> &ToolDef {
        &CHANGE
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let id = args["id"].as_str().unwrap_or_default();
            let changed = catalog::change(&ctx.db, ctx.scope, id, &args["value"])
                .await
                .map_err(|e| match e.kind {
                    ErrorKind::Validation => ToolError::Invalid(e.message),
                    _ => ToolError::Failed(e.message),
                })?;
            let (before, after) = (changed.before, changed.after);
            let planned = if id == "timezone" {
                schedules(&ctx, args["move_schedules_from"].as_str()).await?
            } else {
                String::new()
            };
            Ok(ToolOutput {
                content: format!(
                    "Changed {id} from {before} to {after}. To undo, set it back to {before}. The \
                     app shows the change once it reloads its settings.{planned}"
                ),
                summary: said!("Changed the setting {id}.", id = id),
                subject: Subject::new("settings", changed.setting.section),
            })
        })
    }
}
