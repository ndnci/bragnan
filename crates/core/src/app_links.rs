//! Addresses of the web app's screens (ADR-0081), for the links the server sends: notifications,
//! emails, and the return from another service's sign-in page. The whole list of addresses is
//! `contracts/app-routes.json`, written from the app's own table; a test here checks that every
//! link made below is one of them.

use uuid::Uuid;

/// A task.
pub fn task(id: Uuid) -> String {
    format!("/tasks/{id}")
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

/// A person in Memory.
pub fn person(id: Uuid) -> String {
    format!("/memory/people/{id}")
}

/// A subject of the inbox (ADR-0068).
pub fn inbox_subject(id: Uuid) -> String {
    format!("/inbox/{id}")
}

/// An app, by its id (a reverse domain such as `org.example.weather`); None for anything else.
pub fn app(id: &str) -> Option<String> {
    valid_app_id(id).then(|| format!("/apps/{id}"))
}

/// A draft of an app.
pub fn app_draft(id: Uuid) -> String {
    format!("/apps/drafts/{id}")
}

/// The sections of My Bragnan and Administration, and their address.
const SECTIONS: &[(&str, &str)] = &[
    ("general", "/account/general"),
    ("security", "/account/security"),
    ("sessions", "/account/sessions"),
    ("people", "/account/people"),
    ("agent", "/account/agent"),
    ("models", "/account/models"),
    ("voice", "/account/voice"),
    ("permissions", "/account/permissions"),
    ("budgets", "/account/budgets"),
    ("notifications", "/account/notifications"),
    ("email", "/account/email"),
    ("calendars", "/account/calendars"),
    ("addresses", "/account/addresses"),
    ("chats", "/account/chats"),
    ("connections", "/account/connections"),
    ("mcp", "/account/mcp"),
    ("workshop", "/account/workshop"),
    ("apis", "/account/apis"),
    ("storage", "/account/storage"),
    ("drives", "/account/drives"),
    ("github", "/account/github"),
    ("import", "/account/import"),
    ("members", "/admin/members"),
    ("roles", "/admin/roles"),
    ("autonomy", "/admin/autonomy"),
    ("instance", "/admin/instance"),
    ("signOn", "/admin/sign-on"),
    ("audit", "/admin/audit"),
    ("providers", "/admin/providers"),
    ("limits", "/admin/limits"),
    ("localModels", "/admin/local-models"),
    ("voices", "/admin/voices"),
    ("memory", "/admin/memory"),
    ("apps", "/admin/apps"),
    ("kits", "/admin/kits"),
    ("services", "/admin/services"),
    ("chatApps", "/admin/chat-apps"),
    ("githubApp", "/admin/github-app"),
    ("domains", "/admin/domains"),
    ("addressDomain", "/admin/address-domain"),
    ("outgoing", "/admin/outgoing"),
    ("server", "/admin/server"),
    ("locations", "/admin/locations"),
    ("retention", "/admin/retention"),
    ("network", "/admin/network"),
    ("updates", "/admin/updates"),
];

/// A section, by its id in the app (`settingsTabs.ts`); None when there is no such section.
pub fn section(id: &str) -> Option<&'static str> {
    SECTIONS.iter().find(|(s, _)| *s == id).map(|(_, path)| *path)
}

/// The payments of the vault (ADR-0079).
pub const PAYMENTS: &str = "/vault/payments";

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

    /// Whether `link` is one of the app's addresses, as the app lists them.
    fn known(link: &str) -> bool {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../../contracts/app-routes.json")).unwrap();
        let parts: Vec<&str> = link.split('/').collect();
        contract["paths"].as_array().unwrap().iter().any(|p| {
            let pattern: Vec<&str> = p.as_str().unwrap().split('/').collect();
            pattern.len() == parts.len()
                && pattern.iter().zip(&parts).all(|(want, part)| match *want {
                    "{id}" => Uuid::parse_str(part).is_ok(),
                    "{app}" => part.contains('.'),
                    want => want == *part,
                })
        })
    }

    #[test]
    fn every_link_is_an_address_of_the_app() {
        let id = Uuid::now_v7();
        for link in [
            task(id),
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
