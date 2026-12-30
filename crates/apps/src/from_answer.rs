//! An app made from an answer (ADR-0139): the files of a draft whose page is the answer itself. The
//! code writes them, not the assistant: nothing is left out, nothing is added, and it costs nothing.

// cspell:ignore commandes livrer aujourd hui voici

use std::collections::BTreeMap;

use bragnan_apis::Setup;
use bragnan_views::page;
use serde_json::{Value, json};

use crate::manifest::{BRAGNAN_VERSION, README};
use crate::page::without_owner;

/// The file of the page in a draft made here.
pub const PAGE: &str = "page.md";
const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#6d5bd0" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="4"/><path d="M8 9h8M8 13h5"/><circle cx="15.5" cy="15.5" r="1.4"/></svg>
"##;

/// An answer to keep as an app.
pub struct Answer<'a> {
    /// What people call it.
    pub title: &'a str,
    /// The language it is written in.
    pub locale: &'a str,
    pub markdown: &'a str,
    /// Who made it, as the manifest says it.
    pub author: &'a str,
}

/// A connection of the person: its name in the views, its name for people, and where it is.
pub struct Used<'a> {
    pub slug: &'a str,
    pub name: &'a str,
    pub setup: &'a Setup,
}

/// `Open orders` as `open-orders`, in whole words; what no letter of the alphabet says as `page`.
fn slug(title: &str) -> String {
    let title = title.to_ascii_lowercase();
    let mut out = String::new();
    for word in title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if out.is_empty() {
            out.extend(word.chars().take(MOST));
        } else if out.len() + 1 + word.len() <= MOST {
            out.push('-');
            out.push_str(word);
        } else {
            break;
        }
    }
    if out.len() < 3 { "page".into() } else { out }
}

/// The longest name taken from a title.
const MOST: usize = 30;

fn short(text: &str, most: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let cut: String = text.chars().take(most - 1).collect();
    format!("{}…", cut.trim_end())
}

/// The identifier of an app somebody makes for themselves, `n`: another one when it is taken.
pub fn app_id(title: &str, n: usize) -> String {
    let slug = slug(title);
    if n == 0 {
        format!("app.mine.{slug}")
    } else {
        format!("app.mine.{slug}-{}", n + 1)
    }
}

/// The files of the draft. `used`: the connections of the person its views name; one they do not have
/// is an API anybody who installs it still has to connect, and the draft says so when it is built.
pub fn files(id: &str, a: &Answer<'_>, used: &[Used<'_>]) -> BTreeMap<String, String> {
    let name = short(a.title, 60);
    let language = a.locale.split(['-', '_']).next().unwrap_or("en");
    let said = |text: String| {
        let mut all = BTreeMap::from([("en".to_owned(), text.clone())]);
        all.insert(language.to_owned(), text);
        all
    };
    let connections: Vec<Value> = used
        .iter()
        .map(|u| {
            json!({
                "name": u.slug,
                "title": said(short(u.name, 60)),
                "setup": without_owner(u.setup),
            })
        })
        .collect();
    let mut page = json!({ "entry": PAGE });
    if !connections.is_empty() {
        page["connections"] = connections.into();
    }
    let version: semver::Version = BRAGNAN_VERSION
        .parse()
        .unwrap_or_else(|_| semver::Version::new(0, 0, 0));
    let manifest = json!({
        "schema": 2,
        "id": id,
        "version": "1.0.0",
        "api": "^1",
        "bragnan": format!(">={}.{}", version.major, version.minor),
        "categories": ["utilities"],
        "name": said(name.clone()),
        "description": { "en": format!("{}. A page made from an answer of Bragnan.", short(a.title, 300)) },
        "author": { "name": short(a.author, 100) },
        "license": "Apache-2.0",
        "icon": "icon.svg",
        "page": page,
        "changelog": "CHANGELOG.md",
    });
    let mut readme = format!("# {name}\n\nA page made from an answer of Bragnan.\n");
    let asked = page::asked(a.markdown);
    for (sends, title) in [(false, "What it reads"), (true, "What its buttons send")] {
        let lines: Vec<String> = asked
            .iter()
            .filter(|q| q.sends == sends)
            .map(|q| {
                let api = used.iter().find(|u| u.slug == q.api).map_or(&*q.api, |u| u.name);
                format!("- {api}: `{}`\n", q.asks.replace('`', "'"))
            })
            .collect();
        if !lines.is_empty() {
            readme.push_str(&format!("\n## {title}\n\n{}", lines.concat()));
        }
    }
    if !asked.is_empty() {
        readme.push_str(
            "\nIt needs your own connection to each API: choose it with **Configure** once the app is installed. \
             Your key stays in your vault.\n",
        );
    }
    BTreeMap::from([
        (
            "manifest.json".to_owned(),
            serde_json::to_string_pretty(&manifest).unwrap_or_default() + "\n",
        ),
        (PAGE.to_owned(), a.markdown.trim().to_owned() + "\n"),
        (README.to_owned(), readme),
        (
            "CHANGELOG.md".to_owned(),
            "# Changelog\n\n## 1.0.0\n\n- First version.\n".to_owned(),
        ),
        ("icon.svg".to_owned(), ICON.to_owned()),
    ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{drafts, page};
    use bragnan_apis::{Auth, Custom, Kind};

    fn shop() -> Setup {
        Setup::Custom(Custom {
            kind: Kind::Rest,
            base_url: "https://api.shop.example/v1".into(),
            auth: Auth::Bearer,
            headers: BTreeMap::from([
                ("X-Account".to_owned(), "12345".to_owned()),
                ("X-Api-Version".to_owned(), "2026-10".to_owned()),
            ]),
            secret_headers: BTreeMap::from([(
                "X-App-Key".to_owned(),
                bragnan_apis::SecretHeader {
                    field: None,
                    item: Default::default(),
                    before: String::new(),
                },
            )]),
            openapi_url: None,
            docs_url: None,
            test_path: None,
        })
    }

    #[test]
    fn an_answer_becomes_a_draft_that_says_what_it_asks() {
        let body = json!({
            "source": { "api": "shop", "path": "/orders" },
            "items": { "each": "/orders", "give": { "title": "No. {{/id}}", "actions": [
                { "label": "Sent", "call": { "api": "shop", "path": "/orders/{{/id}}/sent", "body": {} } }] } }
        });
        let answer = Answer {
            title: "Les commandes à livrer aujourd’hui",
            locale: "fr",
            markdown: &format!("Voici :\n\n```view:cards\n{body}\n```"),
            author: "Ada",
        };
        let setup = shop();
        let used = [Used {
            slug: "shop",
            name: "Shop of the harbour",
            setup: &setup,
        }];
        let id = app_id(answer.title, 0);
        assert_eq!(id, "app.mine.les-commandes-livrer-aujourd");
        let files = files(&id, &answer, &used);
        for path in files.keys() {
            drafts::check_path(path).unwrap();
        }
        let m = drafts::parse_manifest(&files).unwrap();
        assert_eq!(m.name["fr"], answer.title);
        assert_eq!(
            m.permission_list(),
            [
                "api_read:shop:GET /orders",
                "api_send:shop:POST /orders/{id}/sent"
            ]
        );
        page::matches(m.page.as_ref().unwrap(), &files[PAGE]).unwrap();
        // What the connection of the author holds of theirs stays with them.
        assert!(!files["manifest.json"].contains("12345"));
        assert!(files["manifest.json"].contains("2026-10"));
        assert!(files["README.md"].contains("- Shop of the harbour: `GET /orders`"));
        // A button added afterwards is asked for again.
        let mut before = m.clone();
        before.page.as_mut().unwrap().connections[0].sends.clear();
        assert_eq!(
            m.new_permissions(&before),
            ["api_send:shop:POST /orders/{id}/sent"]
        );
        assert!(page::matches(before.page.as_ref().unwrap(), &files[PAGE]).is_err());
    }

    #[test]
    fn a_name_in_any_alphabet_gives_an_identifier() {
        assert_eq!(app_id("注文一覧", 0), "app.mine.page");
        assert_eq!(app_id("Trip to Lisbon!", 2), "app.mine.trip-to-lisbon-3");
        for id in [
            app_id("注文一覧", 3),
            app_id("a-very-long-title-that-never-ends-at-all", 9),
        ] {
            assert!(crate::manifest::valid_id(&id), "{id}");
        }
    }
}
