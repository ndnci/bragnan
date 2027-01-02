//! Addresses of the web app's screens (ADR-0081), for the links the server sends: notifications,
//! emails, and the return from another service's sign-in page. The whole list of addresses is
//! `contracts/app-routes.json`, written from the app's own table; a test here checks that every
//! link made below is one of them.

use std::sync::LazyLock;

use uuid::Uuid;

/// A task.
pub fn task(id: Uuid) -> String {
    format!("/tasks/{id}")
}

/// A page the person arranged.
pub fn page(id: Uuid) -> String {
    format!("/pages/{id}")
}

/// A home whose devices the person may open.
pub fn home(id: Uuid) -> String {
    format!("/home/{id}")
}

/// A shared space.
pub fn space(id: Uuid) -> String {
    format!("/spaces/{id}")
}

/// A conversation of a shared space.
pub fn thread(id: Uuid) -> String {
    format!("/spaces/conversations/{id}")
}

/// A table.
pub fn table(id: Uuid) -> String {
    format!("/tables/{id}")
}

/// A row of a table.
pub fn table_row(table: Uuid, row: Uuid) -> String {
    format!("/tables/{table}/rows/{row}")
}

/// A topic, with its instructions.
pub fn topic(id: Uuid) -> String {
    format!("/memory/topics/{id}")
}

/// A request of the person, with its conversation.
pub fn request(run: Uuid) -> String {
    format!("/requests/{run}")
}

/// An automation.
pub fn automation(id: Uuid) -> String {
    format!("/automations/{id}")
}

/// A file.
pub fn file(id: Uuid) -> String {
    format!("/files/{id}")
}

/// A skill.
pub fn skill(id: Uuid) -> String {
    format!("/skills/{id}")
}

/// A model being trained, or trained (ADR-0114).
pub fn training(id: Uuid) -> String {
    format!("/account/training/{id}")
}

/// A small model taught one task, with its examples (ADR-0114).
pub fn teaching(id: Uuid) -> String {
    format!("/account/training/taught/{id}")
}

/// A robot that learns in a simulation.
pub fn robot(id: Uuid) -> String {
    format!("/account/training/robots/{id}")
}

/// A person in Memory.
pub fn person(id: Uuid) -> String {
    format!("/memory/people/{id}")
}

/// The inbox.
pub const INBOX: &str = "/inbox";

/// A subject of the inbox (ADR-0068).
pub fn inbox_subject(id: Uuid) -> String {
    format!("/inbox/{id}")
}

/// An app, by its id (a reverse domain such as `org.example.weather`); None for anything else.
pub fn app(id: &str) -> Option<String> {
    valid_app_id(id).then(|| format!("/apps/{id}"))
}

/// A skill in the catalog, by its id there; None for anything else.
pub fn catalog_skill(id: &str) -> Option<String> {
    valid_app_id(id).then(|| format!("/skills/catalog/{id}"))
}

/// A draft of an app.
pub fn app_draft(id: Uuid) -> String {
    format!("/apps/drafts/{id}")
}

/// The sections of My Bragnan and Administration, and their address.
const SECTIONS: &[(&str, &str)] = &[
    ("general", "/account/general"),
    ("home", "/account/home"),
    ("security", "/account/security"),
    ("sessions", "/account/sessions"),
    ("people", "/account/people"),
    ("offered", "/account/offered"),
    ("support", "/account/support"),
    ("agent", "/account/agent"),
    ("brief", "/account/brief"),
    ("models", "/account/models"),
    ("voice", "/account/voice"),
    ("permissions", "/account/permissions"),
    ("budgets", "/account/budgets"),
    ("notifications", "/account/notifications"),
    ("overview", "/account/overview"),
    ("email", "/account/email"),
    ("calendars", "/account/calendars"),
    ("contacts", "/account/contacts"),
    ("bank", "/account/bank"),
    ("healthData", "/account/health-data"),
    ("addresses", "/account/addresses"),
    ("chats", "/account/chats"),
    ("computers", "/account/computers"),
    ("connections", "/account/connections"),
    ("mcp", "/account/mcp"),
    ("workshop", "/account/workshop"),
    ("training", "/account/training"),
    ("apis", "/account/apis"),
    ("waysOut", "/account/ways-out"),
    ("storage", "/account/storage"),
    ("drives", "/account/drives"),
    ("github", "/account/github"),
    ("import", "/account/import"),
    ("backups", "/account/backups"),
    ("members", "/admin/members"),
    ("roles", "/admin/roles"),
    ("directory", "/admin/directory"),
    ("autonomy", "/admin/autonomy"),
    ("instance", "/admin/instance"),
    ("signInProtection", "/admin/sign-in-protection"),
    ("signOn", "/admin/sign-on"),
    ("audit", "/admin/audit"),
    ("providers", "/admin/providers"),
    ("limits", "/admin/limits"),
    ("localModels", "/admin/local-models"),
    ("voices", "/admin/voices"),
    ("memory", "/admin/memory"),
    ("apps", "/admin/apps"),
    ("kits", "/admin/kits"),
    ("features", "/admin/features"),
    ("services", "/admin/services"),
    ("chatApps", "/admin/chat-apps"),
    ("githubApp", "/admin/github-app"),
    ("domains", "/admin/domains"),
    ("addressDomain", "/admin/address-domain"),
    ("outgoing", "/admin/outgoing"),
    ("server", "/admin/server"),
    ("subscription", "/admin/subscription"),
    ("work", "/admin/work"),
    ("locations", "/admin/locations"),
    ("retention", "/admin/retention"),
    ("network", "/admin/network"),
    ("sharedWaysOut", "/admin/shared-ways-out"),
    ("terminal", "/admin/terminal"),
    ("updates", "/admin/updates"),
];

/// A section, by its id in the app (`settingsTabs.ts`); None when there is no such section.
pub fn section(id: &str) -> Option<&'static str> {
    SECTIONS.iter().find(|(s, _)| *s == id).map(|(_, path)| *path)
}

/// Every section, by its id, with its address.
pub fn sections() -> impl Iterator<Item = (&'static str, &'static str)> {
    SECTIONS.iter().copied()
}

/// The goals the assistant keeps at (ADR-0193).
pub const GOALS: &str = "/tasks/goals";
/// The calls the assistant joins (ADR-0222).
pub const CALLS: &str = "/calendar/calls";

/// The payments of the vault (ADR-0079).
pub const PAYMENTS: &str = "/vault/payments";

/// The addresses of the app, as the app lists them.
static PATHS: LazyLock<Vec<String>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct Contract {
        paths: Vec<String>,
    }
    serde_json::from_str::<Contract>(include_str!("../../../contracts/app-routes.json"))
        .map(|c| c.paths)
        .unwrap_or_default()
});

/// Whether `link` is a screen of the app that names nothing the person has: `/files/trash`, `/vault`.
pub fn is_screen(link: &str) -> bool {
    PATHS.iter().any(|p| p == link)
}

/// Whether `link` is an address of the app: `/files`, `/tasks/{id}`… Without a query or a fragment.
pub fn known(link: &str) -> bool {
    if !link.starts_with('/') {
        return false;
    }
    let parts: Vec<&str> = link.split('/').collect();
    PATHS.iter().any(|p| {
        let pattern: Vec<&str> = p.split('/').collect();
        let trail = pattern.last() == Some(&"{trail...}");
        let same = if trail {
            parts.len() >= pattern.len()
        } else {
            parts.len() == pattern.len()
        };
        same && pattern.iter().zip(&parts).all(|(want, part)| match *want {
            "{id}" | "{row}" | "{view}" | "{helper}" => Uuid::parse_str(part).is_ok(),
            "{app}" => valid_app_id(part),
            "{word}" => {
                (1..=64).contains(&part.len())
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            }
            "{date}" => part.len() == 10 && part.bytes().all(|b| b.is_ascii_digit() || b == b'-'),
            "{trail...}" => !part.is_empty(),
            want => want == *part,
        })
    })
}

/// `markdown` with its links to screens of the app (`[Files](/files)`) made into whole addresses, for
/// where the reader is not on the instance's site: a chat app. Anything else is left as it is.
pub fn absolute(markdown: &str, base: &str) -> String {
    let base = base.trim_end_matches('/');
    let mut out = String::with_capacity(markdown.len());
    let mut rest = markdown;
    while let Some(at) = rest.find("](/") {
        let (before, link) = rest.split_at(at + 2);
        out.push_str(before);
        let end = link.find([')', ' ', '\n']).unwrap_or(link.len());
        if link[end..].starts_with(')') && known(&link[..end]) {
            out.push_str(base);
        }
        out.push_str(&link[..end]);
        rest = &link[end..];
    }
    out.push_str(rest);
    out
}

fn valid_app_id(id: &str) -> bool {
    let labels: Vec<&str> = id.split('.').collect();
    (2..=8).contains(&labels.len())
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_the_addresses_of_the_app_are_links_to_it() {
        let id = Uuid::now_v7();
        for yes in [
            "/files".to_owned(),
            format!("/files/{id}/edit"),
            format!("/files/drives/{id}/a/b"),
            "/calendar/day/2026-12-22".into(),
            "/admin/network".into(),
        ] {
            assert!(known(&yes), "{yes}");
        }
        for no in [
            "",
            "files",
            "//evil.example",
            "/nowhere",
            "/files/one",
            "/files/",
            "/files?x=1",
            "/files/../x",
        ] {
            assert!(!known(no), "{no}");
        }
    }

    #[test]
    fn a_chat_app_gets_the_whole_address() {
        let text = "Look in [Files](/files), [here](/nowhere), [there](https://x.example/files) or [é](/account/email).";
        assert_eq!(
            absolute(text, "https://ai.example/"),
            "Look in [Files](https://ai.example/files), [here](/nowhere), [there](https://x.example/files) or \
             [é](https://ai.example/account/email)."
        );
        assert_eq!(absolute("[a](/files", "https://ai.example"), "[a](/files");
    }

    #[test]
    fn every_link_is_an_address_of_the_app() {
        let id = Uuid::now_v7();
        for link in [
            task(id),
            page(id),
            space(id),
            table_row(id, id),
            request(id),
            topic(id),
            robot(id),
            automation(id),
            file(id),
            person(id),
            inbox_subject(id),
            app_draft(id),
            app("org.example.weather").unwrap(),
            PAYMENTS.to_owned(),
        ] {
            assert!(known(&link), "{link}");
        }
        for (section, path) in SECTIONS {
            assert!(known(path), "{section}: {path}");
        }
        assert!(!known("/tasks/nothing"));
        assert!(!known("/nowhere"));
    }

    #[test]
    fn every_section_of_the_app_has_its_address() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/app-routes.json")).unwrap();
        let sections = contract["sections"].as_object().unwrap();
        assert_eq!(sections.len(), SECTIONS.len());
        for (id, path) in sections {
            assert_eq!(section(id), path.as_str(), "{id}");
        }
    }

    #[test]
    fn an_app_link_takes_nothing_but_an_app_id() {
        for bad in ["weather", "../admin", "org..x", "Org.Example", "a.b/../c", ""] {
            assert_eq!(app(bad), None, "{bad}");
        }
    }
}
