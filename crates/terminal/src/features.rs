//! What the instance can do for everyone (ADR-0157): the list of Administration, Features. The names are those of
//! `contracts/features.json`; what is on and why it cannot be changed come from the instance.

use anyhow::{Result, bail};
use bragnan_core::features;
use bragnan_paired::http::{Client, Refused, part};
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::clean;
use crate::things::{Out, rows, text};

/// Its name and what it does; an instance newer than this program may have others.
fn words(id: &str) -> (&'static str, &'static str) {
    features::get(id).map_or(("", ""), |f| (&f.name, &f.about))
}

fn state(feature: &Value) -> &'static str {
    if feature["on"] == true { "on" } else { "off" }
}

/// Why it is not turned on or off here, with what to do.
fn fixed(feature: &Value) -> String {
    match text(feature, "fixed") {
        "" => String::new(),
        "elsewhere" => format!(
            "set up on its screen: bragnan open {}",
            clean(text(feature, "section"))
        ),
        "no_sandbox" => "needs the code sandbox, which this server does not have".into(),
        "not_offered" => "the code sandbox of this server does not offer it".into(),
        "no_manager" => "needs the manager, which this install does not have".into(),
        "server" => "decided by whoever runs this server".into(),
        "role" => "your role does not cover it".into(),
        "in_use" => format!(
            "in use: remove what uses it first, with bragnan open {}",
            clean(text(feature, "section"))
        ),
        other => clean(other),
    }
}

fn marks(feature: &Value) -> String {
    let marks: Vec<&str> = [("sensitive", "sensitive"), ("experimental", "experimental")]
        .into_iter()
        .filter(|(name, _)| feature[*name] == true)
        .map(|(_, said)| said)
        .collect();
    marks.join(", ")
}

fn table(all: &Value, search: &str) -> Vec<Vec<String>> {
    let looked = search.to_lowercase();
    rows(all)
        .iter()
        .map(|f| {
            let id = text(f, "id");
            let (name, about) = words(id);
            vec![
                clean(id),
                state(f).to_owned(),
                name.to_owned(),
                about.to_owned(),
                marks(f),
                fixed(f),
            ]
        })
        .filter(|row| {
            let said = row.join(" ").to_lowercase();
            looked.split_whitespace().all(|word| said.contains(word))
        })
        .collect()
}

pub async fn list(client: &mut Client, search: Option<&str>, out: Out) -> Result<()> {
    let all = match client.get("/api/v1/admin/features").await {
        // Those whose role does not cover the switches see what there is, and ask for it.
        Err(e) if e.downcast_ref::<Refused>().is_some_and(|r| r.status == 403) => {
            return offered(client, search, out).await;
        }
        all => all?,
    };
    let shown = table(&all, search.unwrap_or_default());
    out.list(
        &all,
        &["FEATURE", "NOW", "NAME", "WHAT IT DOES", "MARKS", "NOTE"],
        shown,
        "No such feature.",
    );
    Ok(())
}

fn mine(all: &Value, hidden: &Value, search: &str) -> Vec<Vec<String>> {
    let gone = |id: &str| rows(hidden).iter().any(|h| h == id);
    table(all, search)
        .into_iter()
        .map(|mut row| {
            let f = rows(all).iter().find(|f| text(f, "id") == row[0]);
            row[5] = match f {
                Some(f) if f["asked_at"].is_string() => "asked for, not answered yet".into(),
                Some(f) if f["on"] == true && gone(&row[0]) => "hidden from your menus".into(),
                Some(f) if f["on"] != true => format!("bragnan features ask {}", row[0]),
                _ => String::new(),
            };
            row
        })
        .collect()
}

async fn offered(client: &mut Client, search: Option<&str>, out: Out) -> Result<()> {
    let all = client.get("/api/v1/features").await?;
    let me = client.get("/api/v1/me").await?;
    let shown = mine(
        &all,
        &me["user"]["preferences"]["hidden_features"],
        search.unwrap_or_default(),
    );
    out.list(
        &all,
        &["FEATURE", "NOW", "NAME", "WHAT IT DOES", "MARKS", "NOTE"],
        shown,
        "No such feature.",
    );
    Ok(())
}

/// Asks the administrators to turn one on, or off when it is on.
pub async fn ask_for(client: &mut Client, id: &str, reason: &str, out: Out) -> Result<()> {
    let now = client
        .post(
            &format!("/api/v1/features/{}/ask", part(id)),
            &json!({ "note": reason }),
        )
        .await?;
    out.done(&now, "Asked. You are told as soon as an administrator answers.");
    Ok(())
}

/// Takes the screens of one out of the person's own menus, or puts them back.
pub async fn hide(client: &mut Client, id: &str, hide: bool, out: Out) -> Result<()> {
    let all = client.get("/api/v1/features").await?;
    match rows(&all).iter().find(|f| text(f, "id") == id) {
        None => bail!("no feature “{}”: see bragnan features", clean(id)),
        Some(f) if hide && f["menus"] != true => {
            bail!(
                "“{}” has no screen in your menus: there is nothing to hide",
                clean(id)
            )
        }
        Some(_) => {}
    }
    let me = client.get("/api/v1/me").await?;
    let mut hidden: Vec<&str> = rows(&me["user"]["preferences"]["hidden_features"])
        .iter()
        .filter_map(Value::as_str)
        .filter(|h| *h != id)
        .collect();
    if hide {
        hidden.push(id);
    }
    let now = client
        .call(
            Method::PATCH,
            "/api/v1/me",
            Some(&json!({ "preferences": { "hidden_features": hidden } })),
        )
        .await?;
    let said = if hide {
        "Out of your menus. It goes on working."
    } else {
        "Back in your menus."
    };
    out.done(&now, said);
    Ok(())
}

/// `yes`: nothing is asked first, even for one that opens a way in.
pub async fn turn(client: &mut Client, id: &str, on: bool, yes: bool, out: Out) -> Result<()> {
    let all = client.get("/api/v1/admin/features").await?;
    let Some(feature) = rows(&all).iter().find(|f| text(f, "id") == id) else {
        let ids: Vec<String> = rows(&all).iter().map(|f| clean(text(f, "id"))).collect();
        bail!("no feature “{}”: {}", clean(id), ids.join(", "));
    };
    let why = fixed(feature);
    if !why.is_empty() {
        bail!("“{}” is not changed from here: {why}", clean(id));
    }
    if on
        && !yes
        && feature["sensitive"] == true
        && !ask::sure(&format!(
            "“{}” opens a way in, or lets something out. Turn it on for everyone?",
            clean(id)
        ))?
    {
        return Ok(());
    }
    let now = client
        .call(
            Method::PUT,
            &format!("/api/v1/admin/features/{}", part(id)),
            Some(&json!({ "on": on })),
        )
        .await?;
    let said = if on {
        "On, for everyone."
    } else {
        "Off, for everyone."
    };
    out.done(&now, said);
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_list_says_what_is_on_and_why_the_rest_is_not_changed_here() {
        let all = json!([
            { "id": "browser", "on": true, "fixed": null, "sensitive": false, "experimental": false, "section": "instance" },
            { "id": "web_search", "on": false, "fixed": "elsewhere", "sensitive": false, "experimental": false, "section": "services" },
            { "id": "openai_api", "on": false, "fixed": null, "sensitive": true, "experimental": false, "section": "features" },
        ]);
        let shown = table(&all, "");
        assert_eq!(shown[0][..3], ["browser", "on", "Browser"]);
        assert!(shown[1][5].contains("bragnan open services"));
        assert_eq!(shown[2][4], "sensitive");
        assert_eq!(table(&all, "web PAGES").len(), 1);
        assert!(table(&all, "nothing of the kind").is_empty());
    }

    #[test]
    fn somebody_who_is_no_administrator_sees_what_to_ask_for_and_what_they_hid() {
        let all = json!([
            { "id": "browser", "on": true, "asked_at": null },
            { "id": "github", "on": false, "asked_at": null },
            { "id": "training", "on": false, "asked_at": "2026-12-29T10:00:00Z" },
        ]);
        let notes: Vec<String> = mine(&all, &json!(["browser"]), "")
            .into_iter()
            .map(|row| row[5].clone())
            .collect();
        assert_eq!(
            notes,
            [
                "hidden from your menus",
                "bragnan features ask github",
                "asked for, not answered yet"
            ]
        );
    }

    #[test]
    fn every_reason_of_the_instance_is_said_in_words() {
        let api: Value = serde_json::from_str(include_str!("../../../packages/sdk/openapi.json")).unwrap();
        for reason in rows(&api["components"]["schemas"]["FeatureFixed"]["enum"]) {
            let reason = reason.as_str().unwrap();
            let said = fixed(&json!({ "fixed": reason, "section": "server" }));
            assert!(!said.is_empty() && said != reason, "{reason}");
        }
    }
}
