//! The apps of the person, from a terminal, and the page of one on the web (ADR-0202): the same as the button of its
//! screen.

use anyhow::{Result, ensure};
use reqwest::Method;
use serde_json::{Value, json};

use crate::ask;
use crate::show::{clean, short};
use crate::things::{Out, pick, rows, text, when};
use bragnan_paired::http::{Client, part};

const PUBLIC: &str = "/api/v1/me/public-apps";

/// What is changed of the page of an app on the web; nothing said: as it is.
#[derive(Debug, Default)]
pub struct Web {
    pub live: Option<bool>,
    /// Asks for a new password.
    pub password: bool,
    pub no_password: bool,
    pub stop: bool,
}

/// The apps that are installed, each with its name in English.
async fn installed(client: &mut Client) -> Result<Vec<Value>> {
    let all = client.get("/api/v1/apps").await?;
    Ok(rows(&all["apps"])
        .iter()
        .filter(|a| a["installed"].is_object())
        .map(|a| {
            json!({ "id": a["app_id"], "name": text(&a["name"], "en"), "version": a["installed"]["version"],
                    "on": a["installed"]["enabled"] })
        })
        .collect())
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let all = installed(client).await?;
    let table = all
        .iter()
        .map(|a| {
            let on = if a["on"] == true { "on" } else { "off" };
            vec![
                clean(text(a, "id")),
                clean(text(a, "version")),
                on.into(),
                short(text(a, "name"), 50),
            ]
        })
        .collect();
    out.list(&json!(all), &["ID", "VERSION", "", "APP"], table, "No app yet.");
    Ok(())
}

/// The pages on the web.
pub async fn pages(client: &mut Client, out: Out) -> Result<()> {
    let all = client.get(PUBLIC).await?;
    let table = rows(&all)
        .iter()
        .map(|p| {
            vec![
                short(text(p, "title"), 40),
                when(p, "created_at"),
                p["opened"].to_string(),
                if p["locked"] == true { "yes" } else { "no" }.into(),
                clean(text(p, "url")),
            ]
        })
        .collect();
    let none = "None of your apps is on the web.";
    out.list(
        &all,
        &["APP", "SINCE", "OPENED", "PASSWORD", "ADDRESS"],
        table,
        none,
    );
    Ok(())
}

/// Puts the page of an app on the web as it is now, or takes it off.
pub async fn web(client: &mut Client, said: &str, how: Web, out: Out) -> Result<()> {
    let apps = installed(client).await?;
    let app = pick(&apps, said, "id", "name")?;
    let path = format!("/api/v1/apps/{}/public", part(text(app, "id")));
    let name = short(text(app, "name"), 60);
    if how.stop {
        client.call(Method::DELETE, &path, None).await?;
        out.done(app, &format!("Taken off the web: {name}"));
        return Ok(());
    }
    ensure!(
        !(how.password && how.no_password),
        "say --password or --no-password"
    );
    let all = client.get(PUBLIC).await?;
    let before = rows(&all).iter().find(|p| p["app_id"] == app["id"]);
    let was = |field: &str| before.is_some_and(|p| p[field] == true);
    let password = if how.password {
        Some(ask::password("Password for the visitors: ")?)
    } else {
        None
    };
    let asked = json!({
        "live": how.live.unwrap_or_else(|| was("live")),
        "locked": !how.no_password && (how.password || was("locked")),
        "password": password,
    });
    let page = client.call(Method::PUT, &path, Some(&asked)).await?;
    let mut lines = vec![
        clean(text(&page, "url")),
        format!("Anyone who has this address opens {name} as it is now, without an account."),
    ];
    if page["live"] == true {
        lines.push("They see what it reads through your connections.".into());
    }
    if page["locked"] == true {
        lines.push("It asks for the password.".into());
    }
    out.done(&page, &lines.join("\n"));
    Ok(())
}
