//! Every version of Bragnan and what each changed, for the administrators of the instance: the list of
//! Administration, Updates. Nothing is installed from here.

use anyhow::{Result, bail};
use bragnan_paired::http::Client;
use reqwest::Method;
use serde_json::{Value, json};

use crate::show::{self, clean};
use crate::things::{Out, rows, text, when};

/// All the pages, newest first.
async fn all(client: &mut Client) -> Result<Vec<Value>> {
    let mut found = Vec::new();
    let mut page = 1;
    loop {
        let got = client
            .get(&format!("/api/v1/admin/updates/history?page={page}"))
            .await?;
        found.extend(rows(&got["versions"]).iter().cloned());
        if page >= got["pages"].as_u64().unwrap_or(1) {
            return Ok(found);
        }
        page += 1;
    }
}

fn table(versions: &[Value]) -> Vec<Vec<String>> {
    versions
        .iter()
        .map(|v| {
            let here = match text(v, "state") {
                "current" => "installed",
                "newer" if v["release"]["breaking"] == true => "available, read its notes first",
                "newer" => "available",
                _ => "",
            };
            vec![
                clean(text(&v["release"], "version")),
                clean(text(&v["release"], "date")),
                here.to_owned(),
                when(v, "first_ran_at"),
            ]
        })
        .collect()
}

pub async fn list(client: &mut Client, out: Out) -> Result<()> {
    let versions = all(client).await?;
    let shown = table(&versions);
    out.list(
        &Value::Array(versions),
        &["VERSION", "DATE", "NOW", "FIRST RAN HERE"],
        shown,
        "The list comes with the next check for new versions.",
    );
    Ok(())
}

/// What a version changed, as the project wrote it.
pub async fn notes(client: &mut Client, version: &str, locale: &str, out: Out) -> Result<()> {
    let versions = all(client).await?;
    let Some(found) = versions
        .iter()
        .map(|v| &v["release"])
        .find(|r| text(r, "version") == version.trim_start_matches('v'))
    else {
        bail!("no version “{}”: bragnan versions lists them", clean(version));
    };
    let notes = &found["notes"];
    let written = [locale, "en"].into_iter().find_map(|l| notes[l].as_str());
    let mut said = show::plain(
        written.unwrap_or("No notes for this version."),
        locale,
        client.site(),
    );
    if let Some(shown) = pictures(found, client.site()) {
        said = format!("{}\n\n{shown}", said.trim_end());
    }
    out.done(found, &said);
    Ok(())
}

/// Where the pictures of its notes are seen: a terminal only says that there are some.
fn pictures(release: &Value, site: &str) -> Option<String> {
    let count = rows(&release["pictures"]).len();
    let what = if count == 1 { "picture" } else { "pictures" };
    (count > 0).then(|| {
        format!(
            "{count} {what}: {}/admin/updates/versions",
            site.trim_end_matches('/')
        )
    })
}

/// Has the assistant translate or sum up its notes; the request to follow.
pub async fn asked(client: &mut Client, version: &str, wanted: &str) -> Result<String> {
    let made = client
        .call(
            Method::POST,
            "/api/v1/admin/updates/notes",
            Some(&json!({ "version": version.trim_start_matches('v'), "wanted": wanted })),
        )
        .await?;
    Ok(text(&made["run"], "id").to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_say_where_their_pictures_are() {
        let site = "https://bragnan.example.test/";
        assert_eq!(pictures(&json!({}), site), None);
        assert_eq!(pictures(&json!({ "pictures": [] }), site), None);
        assert_eq!(
            pictures(&json!({ "pictures": [{}, {}] }), site).unwrap(),
            "2 pictures: https://bragnan.example.test/admin/updates/versions"
        );
    }

    #[test]
    fn the_list_says_what_runs_and_what_is_available() {
        let shown = table(&[
            json!({ "release": { "version": "0.15.0", "date": "2027-01-03", "breaking": true }, "state": "newer", "first_ran_at": null }),
            json!({ "release": { "version": "0.14.0", "date": "2027-01-02" }, "state": "newer", "first_ran_at": null }),
            json!({ "release": { "version": "0.13.0", "date": "2026-12-25" }, "state": "current", "first_ran_at": null }),
            json!({ "release": { "version": "0.12.0", "date": "2026-12-25" }, "state": "older", "first_ran_at": null }),
        ]);
        let now: Vec<&str> = shown.iter().map(|r| r[2].as_str()).collect();
        assert_eq!(
            now,
            ["available, read its notes first", "available", "installed", ""]
        );
    }
}
