// cspell:ignore Lilas
//! The person's own settings, and those of the instance for its administrators.

use anyhow::{Context as _, Result, bail, ensure};
use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::ask;
use crate::show::clean;
use crate::things::{Out, rows, text};
use bragnan_paired::http::{Client, part};

/// The person's settings: how it is called here, where it is in `/api/v1/me`, what it is.
const MINE: &[(&str, &str, &str)] = &[
    ("first-name", "first_name", "how your assistant calls you"),
    ("last-name", "last_name", "nothing between quotes for none"),
    ("language", "locale", "a language code, such as fr"),
    (
        "timezone",
        "timezone",
        "such as Europe/Paris; here for the one of this computer",
    ),
    ("theme", "theme", "system, light or dark"),
    (
        "learning",
        "preferences.learning",
        "what is learned from your requests",
    ),
    (
        "topics",
        "preferences.topics",
        "requests filed by themselves: instance, auto, propose or off",
    ),
    (
        "corrections",
        "preferences.corrections",
        "what you correct by hand teaches your assistant: true or false",
    ),
    (
        "corrections-topics",
        "preferences.corrections_topics",
        "the topics you choose for your requests teach it: true or false",
    ),
    (
        "corrections-files",
        "preferences.corrections_files",
        "where you put the files it made teaches it: true or false",
    ),
    (
        "corrections-tasks",
        "preferences.corrections_tasks",
        "what you change in the tasks it created teaches it: true or false",
    ),
    (
        "corrections-approvals",
        "preferences.corrections_approvals",
        "it proposes to stop asking for what you always approve: true or false",
    ),
    (
        "corrections-notifications",
        "preferences.corrections_notifications",
        "it proposes to stop sending what you never open: true or false",
    ),
    (
        "corrections-drafts",
        "preferences.corrections_drafts",
        "how you rewrite its email drafts teaches it: true or false",
    ),
    (
        "corrections-limits",
        "preferences.corrections_limits",
        "it proposes a better limit when the same one keeps stopping your requests: true or false",
    ),
    (
        "go-on-alone",
        "preferences.go_on_alone",
        "how many times a request goes on by itself at a limit of the instance: 0 (never), 1, 2, 3, 5 or 10",
    ),
    (
        "requests-together",
        "preferences.together",
        "your requests see each other, wait for one another and hand work over: true or false",
    ),
    (
        "helpers-talk",
        "preferences.helpers_talk",
        "the helpers of a request tell each other what they find: true or false",
    ),
    (
        "tasks-alone",
        "preferences.tasks_alone",
        "it begins by itself the tasks you leave to it: true or false",
    ),
    (
        "automation-care",
        "preferences.automation_care",
        "it proposes better automations and repairs programs that fail: true or false",
    ),
    (
        "tested-code",
        "preferences.tested_code",
        "code it writes to be kept comes with tests, which it runs: true or false",
    ),
    (
        "sort-files",
        "preferences.sort_files",
        "what Bragnan makes and what you send it go to a folder each: true or false",
    ),
    (
        "memory-tidy",
        "preferences.memory_tidy",
        "what it does when it looks over your memory: propose, apply (puts together what says the same) or off",
    ),
    (
        "memory-tidy-every",
        "preferences.memory_tidy_every",
        "how often it looks over your memory: day, week or month",
    ),
    (
        "memory-reread",
        "preferences.memory_reread",
        "what it finds when it reads your day again at night: apply (keeps it), propose or off",
    ),
    (
        "memory-daily",
        "preferences.memory_daily",
        "the most your memory spends by itself in a day, in hundredths: 0 (as the instance), 2, 5, 10, 20, 50, 100 or 500",
    ),
    (
        "second-opinion",
        "preferences.second_opinion",
        "a second look at the weighty actions nobody asks you about: free (where it acts without asking), always or never",
    ),
    (
        "advice",
        "preferences.advice",
        "it proposes what you could have chosen, such as thinking longer or letting a request go first: true or false",
    ),
    (
        "usual-thinking",
        "preferences.usual_thinking",
        "how much every new request thinks, unless you say otherwise: auto (as the model does), quick or deep",
    ),
    (
        "usual-research",
        "preferences.usual_research",
        "every new request is a deep research, slower and much dearer: true or false",
    ),
    (
        "usual-check",
        "preferences.usual_check",
        "every new request checks its answer before it gives it: true or false",
    ),
    (
        "usual-fast",
        "preferences.usual_fast",
        "every new request gives a quick answer, with less checked: true or false",
    ),
    (
        "usual-accept-all",
        "preferences.usual_accept_all",
        "every new conversation accepts beforehand what your assistant does, but for a few things such as paying: true or false",
    ),
    (
        "usual-budget-micros",
        "preferences.usual_budget_micros",
        "the most each new request may cost, in millionths of the currency of the instance; 0 for no limit of its own",
    ),
    (
        "usual-minutes",
        "preferences.usual_minutes",
        "how long each new request may work, in minutes; 0 for no limit of its own",
    ),
    (
        "hide-personal",
        "preferences.hide_personal",
        "your personal data is taken out of what is sent to models elsewhere: true or false",
    ),
    (
        "hidden-words",
        "preferences.hidden_words",
        "what is hidden besides addresses and numbers: a street,the name of a relative… or none",
    ),
    (
        "health-online",
        "preferences.health_online",
        "online models may read what your phone says of your health: true or false",
    ),
    (
        "cards-hours",
        "preferences.cards_hours",
        "hours the card of a finished request stays; 0: for good",
    ),
    (
        "cards-private",
        "preferences.cards_private",
        "private conversations among the cards: true or false",
    ),
    (
        "hologram",
        "preferences.hologram",
        "the sphere shows what it is doing, above it: true or false",
    ),
    (
        "right-click",
        "preferences.right_click",
        "a right-click in a browser opens the menu of Bragnan: true or false",
    ),
    (
        "layout",
        "preferences.layout",
        "the home screen in a browser: instance, presence, presence-thread, presence-wide, classic, workbench or focus",
    ),
    (
        "layout-phone",
        "preferences.layout_phone",
        "the home screen in the browser of a phone: same (as on a wide screen), presence, presence-thread, classic or focus",
    ),
    (
        "first-page",
        "preferences.first_page",
        "what opens when you come to Bragnan: one of your pages, by its name, or none for the home screen",
    ),
    (
        "colour",
        "preferences.accent",
        "the colour of the interface: instance, violet, blue, sky, teal, green, amber, orange, red, pink or grey",
    ),
    (
        "sphere",
        "preferences.sphere",
        "the sphere on the home screen: layout (as it is arranged), on or off",
    ),
    (
        "cards-open",
        "preferences.cards_open",
        "cards unfolded: true or false",
    ),
    (
        "steps-open",
        "preferences.steps_open",
        "steps shown above an answer: true or false",
    ),
    (
        "shortcuts",
        "preferences.header",
        "buttons at the top of the app: files,tasks,theme… or none",
    ),
];

/// The settings that are lists, written with commas.
const LISTS: [&str; 2] = ["preferences.header", "preferences.hidden_words"];

pub async fn mine(client: &mut Client, out: Out) -> Result<()> {
    let user = client.get("/api/v1/me").await?["user"].take();
    let table = MINE
        .iter()
        .map(|(name, at, about)| {
            let value = at.split('.').fold(&user, |v, key| &v[key]);
            let value = match value {
                Value::String(s) => s.clone(),
                Value::Array(all) if all.is_empty() => "none".into(),
                Value::Array(all) => all.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(","),
                other => other.to_string(),
            };
            vec![(*name).to_owned(), clean(&value), (*about).to_owned()]
        })
        .collect();
    out.list(&user, &["SETTING", "VALUE", "WHAT"], table, "");
    if !out.json {
        eprintln!(
            "{}",
            out.ink.quiet(
                "To change one: bragnan settings set language fr. Every other one: bragnan open settings"
            )
        );
    }
    Ok(())
}

/// What is sent to change one: a number and a yes or no as such.
fn change(name: &str, value: &str) -> Result<Value> {
    let Some((_, at, _)) = MINE.iter().find(|(n, ..)| *n == name) else {
        let names: Vec<&str> = MINE.iter().map(|m| m.0).collect();
        bail!("no setting “{}”: {}", clean(name), names.join(", "));
    };
    let value = match value {
        "none" | "" if LISTS.contains(at) => json!([]),
        all if LISTS.contains(at) => all.split(',').map(|i| json!(i.trim())).collect(),
        "true" => json!(true),
        "false" => json!(false),
        v => v.parse::<i64>().map_or_else(|_| json!(v), |n| json!(n)),
    };
    Ok(match at.split_once('.') {
        Some((group, key)) => json!({ group: { key: value } }),
        // A name can be a number.
        None => json!({ *at: value.as_str().map_or_else(|| value.to_string(), str::to_owned) }),
    })
}

pub async fn set_mine(client: &mut Client, name: &str, value: &str, out: Out) -> Result<()> {
    // One of their own arrangements goes by its name.
    let own = match name {
        "layout" | "layout-phone" => crate::layouts::own(&client.get("/api/v1/me").await?, value),
        _ => None,
    };
    let value = own.as_deref().unwrap_or(value);
    if name == "first-page" {
        return crate::pages::first(client, Some(value).filter(|v| !matches!(*v, "none" | "")), out).await;
    }
    let me = client
        .call(Method::PATCH, "/api/v1/me", Some(&change(name, value)?))
        .await?;
    out.done(&me["user"], "Changed.");
    Ok(())
}

/// The time zone this computer is set to.
fn here() -> Result<String> {
    jiff::tz::TimeZone::system()
        .iana_name()
        .map(str::to_owned)
        .context("this computer does not say its time zone: give it, such as Europe/Paris")
}

/// Changes the time zone of the account. What was planned in the old one keeps it, unless the person wants it to follow
/// (ADR-0227).
pub async fn set_zone(client: &mut Client, value: &str, from: Option<&str>, out: Out) -> Result<()> {
    let zone = if value == "here" {
        here()?
    } else {
        value.to_owned()
    };
    let before = client.get("/api/v1/me").await?["user"].take();
    let me = client
        .call(Method::PATCH, "/api/v1/me", Some(&json!({ "timezone": zone })))
        .await?;
    out.done(&me["user"], &format!("Your time zone is {}.", clean(&zone)));
    let old = from.unwrap_or_else(|| text(&before, "timezone"));
    let zones = client.get("/api/v1/automations/time-zones").await?;
    let Some(count) = rows(&zones["others"])
        .iter()
        .find(|z| text(z, "timezone") == old)
        .and_then(|z| z["count"].as_i64())
    else {
        return Ok(());
    };
    let follow = from.is_some()
        || (!out.json
            && ask::someone()
            && ask::sure(&format!(
                "{count} of your automations and reminders still go by {}. Should they go by the new zone, at the same \
                 hour?",
                clean(old)
            ))?);
    if follow {
        let done = client
            .call(
                Method::POST,
                "/api/v1/automations/time-zones",
                Some(&json!({ "from": old })),
            )
            .await?;
        if !out.json {
            println!("{} changed.", done["moved"]);
        }
    } else if !out.json {
        eprintln!(
            "{}",
            out.ink.quiet(&format!(
                "{count} automations and reminders still go by {0}. To change them: bragnan settings set timezone {zone} \
                 --schedules-from {0}",
                clean(old)
            ))
        );
    }
    Ok(())
}

// ── The instance ────────────────────────────────────────────────────────────

fn settings(all: &Value) -> impl Iterator<Item = (&Value, &Value)> {
    rows(&all["groups"])
        .iter()
        .flat_map(|g| rows(&g["settings"]).iter().map(move |s| (g, s)))
}

fn one<'a>(all: &'a Value, id: &str) -> Result<&'a Value> {
    settings(all)
        .map(|(_, s)| s)
        .find(|s| text(s, "id") == id)
        .with_context(|| format!("no setting “{}”: bragnan admin settings lists them", clean(id)))
}

fn shown(field: &Value) -> String {
    match (text(field, "kind"), field["value"].as_str()) {
        ("secret", _) if field["set"] == true => "(set)".into(),
        (_, Some(value)) => clean(value),
        _ => "-".into(),
    }
}

pub async fn instance(client: &mut Client, words: Option<&str>, out: Out) -> Result<()> {
    let all = client.get("/api/v1/admin/settings").await?;
    let words = words.unwrap_or_default().to_lowercase();
    let mut table = Vec::new();
    for (group, setting) in settings(&all) {
        for field in rows(&setting["fields"]) {
            let row = vec![
                clean(text(setting, "id")),
                clean(text(field, "name")),
                shown(field),
                clean(text(setting, "source")),
                clean(text(group, "id")).replace('_', " "),
                accepts(field),
            ];
            if row.join(" ").to_lowercase().contains(&words) {
                table.push(row);
            }
        }
    }
    out.list(
        &all,
        &["SETTING", "FIELD", "VALUE", "SET BY", "SCREEN", "ACCEPTS"],
        table,
        "No such setting.",
    );
    Ok(())
}

fn accepts(field: &Value) -> String {
    match text(field, "kind") {
        "toggle" => "true, false".into(),
        "choice" => {
            let all: Vec<String> = rows(&field["choices"])
                .iter()
                .filter_map(|c| c.as_str().map(clean))
                .collect();
            all.join(", ")
        }
        "number" | "decimal" => {
            let bound = |name: &str| field[name].as_f64().map(|n| n.to_string()).unwrap_or_default();
            let zero = if field["zero"] == true {
                ", 0: no limit"
            } else {
                ""
            };
            let suits = match field["recommended"].as_f64() {
                Some(n) => format!(", {n} recommended for this server"),
                None => String::new(),
            };
            format!("{} to {}{zero}{suits}", bound("min"), bound("max"))
        }
        kind => clean(kind),
    }
}

/// All the values of a setting, with the ones changed: a field left out would go back to its default.
fn values(setting: &Value, changes: &[(String, String)]) -> Result<Map<String, Value>> {
    let fields = rows(&setting["fields"]);
    let mut values = Map::new();
    for field in fields {
        if text(field, "kind") != "secret" && field["value"] != field["default"] && !field["value"].is_null()
        {
            values.insert(text(field, "name").to_owned(), field["value"].clone());
        }
    }
    for (name, value) in changes {
        let known = fields.iter().any(|f| text(f, "name") == name);
        let names: Vec<&str> = fields.iter().map(|f| text(f, "name")).collect();
        ensure!(
            known,
            "“{}” has no field “{}”: {}",
            clean(text(setting, "id")),
            clean(name),
            names.join(", ")
        );
        values.insert(name.clone(), json!(value));
    }
    Ok(values)
}

/// A sensitive setting asks for the password when the sign-in is not recent.
fn confirm(all: &Value, setting: &Value) -> Result<Option<String>> {
    if setting["sensitive"] != true || all["needs_password"] != true {
        return Ok(None);
    }
    ensure!(
        all["has_password"] == true,
        "this setting needs a recent sign-in: pair this computer again, or change it in the app"
    );
    ask::password("Your password: ").map(Some)
}

pub async fn set(client: &mut Client, id: &str, pairs: &[String], out: Out) -> Result<()> {
    let all = client.get("/api/v1/admin/settings").await?;
    let setting = one(&all, id)?;
    ensure!(
        text(setting, "source") != "environment",
        "this one is set by the environment of the server, which wins over the app"
    );
    let mut changes = Vec::new();
    for pair in pairs {
        let (name, value) = pair.split_once('=').context("write each change as field=value")?;
        // A key never has to be written in the history of the shell.
        let value = if value == "?" {
            ask::password(&format!("{}: ", clean(name)))?
        } else {
            value.to_owned()
        };
        changes.push((name.trim().to_owned(), value));
    }
    ensure!(
        !changes.is_empty(),
        "write what to change as field=value (field=? asks for it, hidden)"
    );
    let values = values(setting, &changes)?;
    let body = json!({ "values": values, "password": confirm(&all, setting)? });
    let now = client
        .call(
            Method::PUT,
            &format!("/api/v1/admin/settings/{}", part(id)),
            Some(&body),
        )
        .await?;
    out.done(one(&now, id)?, "Changed. It applies now.");
    Ok(())
}

pub async fn reset(client: &mut Client, id: &str, yes: bool, out: Out) -> Result<()> {
    let all = client.get("/api/v1/admin/settings").await?;
    let setting = one(&all, id)?;
    if !yes
        && !ask::sure(&format!(
            "Put “{}” back to its default, its keys included?",
            clean(id)
        ))?
    {
        return Ok(());
    }
    let body = json!({ "password": confirm(&all, setting)? });
    let now = client
        .call(
            Method::DELETE,
            &format!("/api/v1/admin/settings/{}", part(id)),
            Some(&body),
        )
        .await?;
    out.done(one(&now, id)?, "Back to its default.");
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_change_keeps_the_other_fields() {
        let setting = json!({ "id": "mail", "fields": [
            { "name": "host", "kind": "text", "value": "a.example", "default": null },
            { "name": "port", "kind": "number", "value": "587", "default": "587" },
            { "name": "password", "kind": "secret", "set": true },
        ] });
        let to = |name: &str, value: &str| values(&setting, &[(name.into(), value.into())]);
        assert_eq!(
            Value::from(to("port", "25").unwrap()),
            json!({ "host": "a.example", "port": "25" })
        );
        // A secret is not sent back: the instance keeps it.
        assert_eq!(
            Value::from(to("host", "b.example").unwrap()),
            json!({ "host": "b.example" })
        );
        assert!(
            to("prot", "1")
                .unwrap_err()
                .to_string()
                .contains("host, port, password")
        );
    }

    #[test]
    fn my_settings_are_sent_as_what_they_are() {
        assert_eq!(change("language", "fr").unwrap(), json!({ "locale": "fr" }));
        assert_eq!(change("first-name", "42").unwrap(), json!({ "first_name": "42" }));
        assert_eq!(
            change("cards-hours", "24").unwrap(),
            json!({ "preferences": { "cards_hours": 24 } })
        );
        assert_eq!(
            change("steps-open", "false").unwrap(),
            json!({ "preferences": { "steps_open": false } })
        );
        assert_eq!(
            change("shortcuts", "files, theme").unwrap(),
            json!({ "preferences": { "header": ["files", "theme"] } })
        );
        assert_eq!(
            change("shortcuts", "none").unwrap(),
            json!({ "preferences": { "header": [] } })
        );
        assert_eq!(
            change("hidden-words", "rue des Lilas, 42").unwrap(),
            json!({ "preferences": { "hidden_words": ["rue des Lilas", "42"] } })
        );
        assert_eq!(
            change("colour", "red").unwrap(),
            json!({ "preferences": { "accent": "red" } })
        );
        assert!(change("no-such-setting", "red").is_err());
    }
}
