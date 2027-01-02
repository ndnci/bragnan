//! Showing the way in the app (ADR-0059): `show_in_app` puts a guide on the person's screen. Each
//! step darkens everything but one place, opens the panel or section it is in and shows a few
//! words the agent wrote. The places are a fixed list: the agent names one, it never sends a
//! selector, a link or code, and the guide never clicks or types for the person.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bragnan_core::access::Capabilities;
use bragnan_core::error::Error;
use bragnan_db::{db_err, sqlx};
use bragnan_providers::BoxFuture;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Effect, Risk, Tool, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::events;
use crate::protocol::EventType;
use crate::settings_catalog;

pub const SHOW_IN_APP: &str = "show_in_app";
/// Steps of one guide: enough to show a path, short enough to be followed.
pub const MAX_STEPS: usize = 8;
/// Characters of one step's text.
pub const MAX_TEXT: usize = 400;

/// The places of the app and what is there, for the model. `menu.*` are the items around the
/// sphere (`menu.ts`), `section.*` the sections of My Bragnan and Administration
/// (`settingsTabs.ts`), the others single controls (`guide.ts` in the web app).
#[rustfmt::skip]
pub const PLACES: &[(&str, &str)] = &[
    ("sphere", "opens the menu of every place in the app"),
    ("composer", "where the person writes to you"),
    ("attach", "adds files to a message"),
    ("voice", "speaks instead of typing"),
    ("search", "finds anything in the app"),
    ("inbox", "notifications and approvals waiting"),
    ("avatar", "the same places as the menu, the theme and signing out; the eye of a row adds it to the bar at the top"),
    ("menu.activity", "what you did, live and past"),
    ("menu.files", "files and folders"),
    ("menu.memory", "what you remember, topics, documents, people"),
    ("menu.vault", "passwords, cards, purchase rules"),
    ("menu.tasks", "tasks, lists, calendar, reminders, goals"),
    ("menu.tables", "tables people make, their rows and views"),
    ("menu.calendar", "events of the connected calendars and tasks due, by day, week or month"),
    ("menu.automations", "work done on a schedule or on an event"),
    ("menu.home", "the homes of the person: their lights, shutters, heating and sensors by room"),
    ("menu.stats", "tokens and costs"),
    ("menu.apps", "apps: the catalog, installed apps, updates, publishing"),
    ("menu.skills", "skills"),
    ("menu.health", "state of the server"),
    ("menu.account", "My Bragnan, the person's own settings"),
    ("menu.admin", "Administration, for administrators"),
    ("requests.find", "every topic and request of the person, and finding one again"),
    ("files.upload", "adds files"),
    ("memory.add", "writes something to remember"),
    ("tasks.add", "adds a task"),
    ("vault.add", "adds a password or a card"),
    ("automations.add", "creates an automation"),
    ("section.general", "name, language, theme, time zone"),
    ("section.home", "how the person's home screen is arranged, the sphere and its hologram, the cards kept on it"),
    ("section.security", "password, two-step sign-in, passkeys"),
    ("section.sessions", "signed-in devices, pairing a phone"),
    ("section.people", "shared workspaces and invitations"),
    ("section.offered", "everything this Bragnan can do for the person: hide what they do not use, ask an administrator to turn something on or off"),
    ("section.support", "help from the people of Bragnan: Discord, GitHub issues; giving to the project"),
    ("section.agent", "guide, setup assistant, browser recording"),
    ("section.models", "AI models, providers, API keys"),
    ("section.voice", "speech, reading answers aloud"),
    ("section.permissions", "what you may do without asking"),
    ("section.budgets", "your spending limits and usage"),
    ("section.notifications", "push, email, quiet hours"),
    ("section.brief", "the morning brief: its time, its days, what it looks at"),
    ("section.overview", "every account the person can connect, on one page"),
    ("section.email", "email accounts"),
    ("section.calendars", "calendar accounts (Google, Outlook, CalDAV, ICS links), calendars shown"),
    ("section.contacts", "address books (Google, Outlook, iCloud and other CardDAV servers, a vCard file), read only"),
    ("section.bank", "bank accounts, read only: connecting one, giving a statement file, their lines"),
    ("section.healthData", "health data of the person's phone: steps, sleep, heart, weight, workouts, and which models may read it"),
    ("section.addresses", "the person's own addresses on this server's domain"),
    ("section.chats", "Telegram, WhatsApp and other chats"),
    ("section.connections", "accounts of other services"),
    ("section.mcp", "MCP servers"),
    ("section.workshop", "the workshop: software Bragnan installed for the person, its snapshots"),
    ("section.computers", "the person's computers connected to Bragnan and what each one allows"),
    ("section.training", "models trained on the person's own tables"),
    ("section.apis", "API connections: Notion, Linear, Stripe, any REST or GraphQL API"),
    ("section.storage", "space used"),
    ("section.drives", "Google Drive, OneDrive, Dropbox, Nextcloud, S3"),
    ("section.waysOut", "the person's ways out: their home connection, a VPN or a proxy, for sites that refuse this server"),
    ("section.github", "the person's GitHub connection and where Bragnan's app is installed"),
    ("section.import", "import from another assistant, and undoing an import"),
    ("section.backups", "the person's own backups: make one, go back to one"),
    ("section.instance", "instance permissions, sandbox"),
    ("section.providers", "AI models shared with everyone"),
    ("section.limits", "limits on everyone, prices, currency"),
    ("section.localModels", "models that run on this server: install, download, remove"),
    ("section.voices", "speech models on this server"),
    ("section.memory", "memory search model"),
    ("section.locations", "where files are stored"),
    ("section.outgoing", "the email account this server sends from"),
    ("section.addressDomain", "the domain of people's own addresses and its DNS records"),
    ("section.domains", "the domains that open this Bragnan, their DNS records, the main domain"),
    ("section.server", "the server's optional parts, backups and antivirus"),
    ("section.subscription", "the plan of an instance that a hosting service runs, its price, credit and invoices"),
    ("section.work", "what the server is doing now and what uses it: jobs and requests, stopping one"),
    ("section.updates", "new versions"),
    ("section.members", "accounts of the instance: give one a role, deactivate or reactivate it"),
    ("section.directory", "the company directory: people and groups that come from it (SCIM, LDAP)"),
    ("section.roles", "roles: what each person may do and use, and how much they may spend"),
    ("section.autonomy", "how much Bragnan does without asking, and what always asks"),
    ("section.audit", "the audit log: who did what and when"),
    ("section.apps", "who may install apps, Python apps"),
    ("section.features", "everything that is on or off for everyone, in one list, with a switch for each"),
    ("section.kits", "science kits for everyone's workshop: install, update, uninstall"),
    ("section.githubApp", "the instance's GitHub App: create, test or remove it"),
    ("section.services", "Google, Microsoft and Dropbox sign-in for everyone: register Bragnan there"),
    ("section.signInProtection", "wrong passwords: how many are allowed, who is held back, and the check against robots of the sign-in page"),
    ("section.signOn", "single sign-on with an identity provider (OpenID Connect)"),
    ("section.chatApps", "this server's Telegram bot, WhatsApp number and phone notifications"),
    ("section.retention", "file sizes, space per person, trash, how long a sign-in lasts, request limit"),
    ("section.sharedWaysOut", "the ways out of everyone: a VPN or a proxy, for sites that refuse this server"),
    ("section.terminal", "a terminal of the server, which administrators open with a code"),
    ("section.network", "servers of the private network that may be reached, app catalogs, trusted publishers"),
];

/// Whether a place is there for someone whose role allows `has` (ADR-0096).
fn there(place: &str, has: Capabilities) -> bool {
    if place == "menu.admin" {
        return has.any_administration();
    }
    place
        .strip_prefix("section.")
        .and_then(settings_catalog::needs)
        .is_none_or(|c| has.has(c))
}

pub fn all() -> Vec<Arc<dyn Tool>> {
    vec![Arc::new(ShowInApp)]
}

struct ShowInApp;

static SHOW_DEF: LazyLock<ToolDef> = LazyLock::new(|| {
    let places: Vec<String> = PLACES.iter().map(|(id, what)| format!("{id} ({what})")).collect();
    let ids: Vec<&str> = PLACES.iter().map(|(id, _)| *id).collect();
    ToolDef {
        name: SHOW_IN_APP,
        title: "Show in the app",
        // Short on purpose: these words decide when the tool is offered (`toolset`). The places
        // are described in the schema.
        description: "Shows where something is in the Bragnan app: opens the right screen and \
                      highlights a button, a section or a setting, with your words next to it. Use it \
                      when the person cannot find something here or asks where it is in the interface. \
                      It never clicks for them.",
        parameters: json!({
            "type": "object",
            "properties": {
                "steps": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_STEPS,
                    "description": "One per place, in the order the person would follow",
                    "items": {
                        "type": "object",
                        "properties": {
                            "place": { "type": "string", "enum": ids, "description": places.join("; ") },
                            "text": { "type": "string", "minLength": 1, "maxLength": MAX_TEXT,
                                      "description": "Plain text in their language: what it is, what to do there" }
                        },
                        "required": ["place", "text"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["steps"],
            "additionalProperties": false
        }),
        effect: Effect::Read,
        risk: Risk::Low,
        timeout: Duration::from_secs(10),
        internal: false,
        core: false,
    }
});

impl Tool for ShowInApp {
    fn def(&self) -> &ToolDef {
        &SHOW_DEF
    }

    fn call(&self, ctx: ToolCtx, args: Value) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            let steps: Vec<(String, String)> = args["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    let place = s["place"].as_str()?;
                    let text = s["text"].as_str()?.trim();
                    (!text.is_empty()).then(|| (place.to_owned(), text.to_owned()))
                })
                .collect();
            if steps.is_empty() {
                return Err(ToolError::Invalid("say something about each place".into()));
            }
            let mut tx = ctx.db.scoped(ctx.scope).await?;
            if !asked_on_screen(&mut tx, ctx.run_id).await? {
                return Err(ToolError::Invalid(
                    "Nothing can be pointed at where the person reads this: a chat app, a terminal, a \
                     phone, an automation. Tell them the way in words instead, with the link to the screen."
                        .into(),
                ));
            }
            let has = bragnan_db::capabilities(&mut tx).await?;
            if let Some((place, _)) = steps.iter().find(|(p, _)| !there(p, has)) {
                return Err(ToolError::Invalid(format!(
                    "{place} is not there for this person: their role on this instance does not allow it. \
                     Tell them to ask an administrator."
                )));
            }
            let shown: Vec<Value> = steps
                .iter()
                .map(|(place, text)| json!({ "place": place, "text": text }))
                .collect();
            events::append(
                &mut tx,
                ctx.scope.tenant_id,
                ctx.run_id,
                Some(ctx.step_id),
                EventType::GuideShown,
                json!({ "step_id": ctx.step_id, "steps": shown }),
            )
            .await?;
            tx.commit().await.map_err(db_err)?;
            Ok(ToolOutput {
                content: "The guide opens on their screen when you finish answering, and they can open \
                          it again from your answer. Answer in a sentence or two without repeating the \
                          steps."
                    .into(),
                summary: said!("Prepared a guide of {n} steps.", n = steps.len()),
                subject: None,
            })
        })
    }
}

/// Whether the person wrote this request on a screen that can show a guide (not in a chat, an
/// automation or a helper's work).
async fn asked_on_screen(tx: &mut bragnan_db::Tx, run_id: Uuid) -> Result<bool, Error> {
    sqlx::query_scalar("SELECT shows_guides AND parent_run_id IS NULL FROM runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_err)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bragnan_core::access::Capability;

    /// Every place exists in the web app, and every place of the web app is offered.
    #[test]
    fn places_match_the_web_app() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/web/src/lib");
        let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("read a file of the web app");
        let ids = |text: &str, prefix: &str| -> Vec<String> {
            text.split("id: \"")
                .skip(1)
                .map(|s| format!("{prefix}{}", s.split('"').next().unwrap_or_default()))
                .collect()
        };
        let guide = read("guide.ts");
        let table = guide
            .split("export const controls")
            .nth(1)
            .and_then(|s| s.split("\n}").next())
            .unwrap();
        let mut expected: Vec<String> = table
            .lines()
            .filter_map(|l| {
                l.trim()
                    .split_once(": {")
                    .map(|(k, _)| k.trim_matches('"').to_owned())
            })
            .collect();
        // The places the menus do not have are single controls.
        let menu = read("menu.ts");
        let menu = menu.split("export const placesApart").next().unwrap_or_default();
        expected.extend(ids(menu, "menu."));
        expected.extend(ids(&read("settingsTabs.ts"), "section."));
        expected.sort();
        let mut offered: Vec<String> = PLACES.iter().map(|(id, _)| (*id).to_owned()).collect();
        offered.sort();
        assert_eq!(offered, expected);
    }

    #[test]
    fn administration_is_for_the_roles_that_allow_it() {
        let none = Capabilities::default();
        assert!(there("menu.account", none) && there("section.models", none) && there("sphere", none));
        assert!(there("section.github", none) && !there("section.githubApp", none));
        assert!(!there("menu.admin", none) && !there("section.updates", none));
        let audit: Capabilities = [Capability::Audit].into_iter().collect();
        assert!(there("menu.admin", audit) && there("section.audit", audit) && !there("section.apps", audit));
        // Every section, in the space the web app has it in.
        let tabs = include_str!("../../../../apps/web/src/lib/settingsTabs.ts");
        let mut read = 0;
        for entry in tabs.split("id: \"").skip(1) {
            let id = entry.split('"').next().unwrap_or_default();
            let Some(panel) = entry.split("panel: \"").nth(1).and_then(|s| s.split('"').next()) else {
                continue;
            };
            let needs = entry.split("needs: \"").nth(1).and_then(|s| s.split('"').next());
            assert_eq!(settings_catalog::needs(id).map(Capability::as_str), needs, "{id}");
            assert_eq!(needs.is_some(), panel == "admin", "{id}");
            read += 1;
        }
        assert!(read > 30, "{read}");
    }
}
