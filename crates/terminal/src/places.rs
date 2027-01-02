//! Everything everywhere (ADR-0111): for each screen of the app, what does the same in a terminal. A test
//! compares this table with the app's own list of screens, and with the operations of the API.

use anyhow::{Context as _, Result, bail};

/// How something of a screen is done here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// `bragnan <command>`
    Command(&'static str),
    /// `bragnan api <call>`
    Api(&'static str),
    /// It needs a screen: why.
    Screen(&'static str),
}
use Way::{Api, Command, Screen};

pub const PLACES: &[(&str, Way)] = &[
    ("/", Command("chat")),
    ("/requests/{id}", Command("requests follow <request>")),
    ("/requests", Command("requests topics")),
    ("/requests/table", Command("requests topics")),
    ("/requests/cards", Command("requests topics")),
    ("/requests/canvas", Command("requests topics --sort requests")),
    ("/requests/search", Command("requests search <words>")),
    ("/requests/find", Command("requests find <what you remember>")),
    ("/requests/{id}/details", Command("requests sources <request>")),
    ("/requests/{id}/answer", Command("requests follow <request>")),
    ("/spaces", Command("spaces")),
    ("/spaces/all", Command("spaces")),
    ("/spaces/{id}", Command("spaces --in <space>")),
    ("/spaces/{id}/automations", Command("spaces automations <space>")),
    ("/spaces/{id}/settings", Command("instructions --space <space>")),
    (
        "/spaces/conversations/{id}",
        Command("spaces show <conversation>"),
    ),
    ("/interpreter", Command("interpret --to <language> <words>")),
    (
        "/talk",
        Screen("a terminal has no microphone: `bragnan chat` is the same talk, written"),
    ),
    ("/requests/{id}/compare", Command("requests compare <request>")),
    ("/requests/{id}/helpers", Command("requests helpers <request>")),
    (
        "/requests/{id}/helpers/{helper}",
        Command("requests helpers <request>"),
    ),
    ("/inbox", Command("inbox")),
    ("/inbox/{id}", Command("inbox --answer")),
    ("/activity", Command("requests")),
    ("/activity/{id}", Command("requests follow <request>")),
    ("/files", Command("files")),
    ("/files/recent", Api("GET /files?recent=true")),
    ("/files/favorites", Api("GET /files?favorites=true")),
    ("/files/trash", Command("files --trash")),
    ("/files/sorting", Api("GET /files/sorting")),
    ("/files/folders/{id}", Command("files --in <folder>")),
    ("/files/drives/{id}", Api("GET /drives")),
    ("/files/drives/{id}/{trail...}", Api("GET /drives")),
    ("/files/{id}", Command("files get <file>")),
    ("/files/{id}/edit", Command("files edit <file>")),
    ("/memory", Command("memory")),
    ("/memory/topics", Command("topics")),
    ("/memory/documents", Api("GET /memory/sources")),
    ("/memory/knowledge", Command("memory")),
    ("/memory/graph", Api("GET /memory/graph")),
    ("/memory/people", Api("GET /people")),
    ("/memory/topics/{id}", Command("instructions <topic>")),
    ("/memory/knowledge/{id}", Command("memory search <words>")),
    ("/memory/people/{id}", Api("GET /people")),
    ("/vault", Api("GET /vault/items")),
    ("/vault/transfer", Api("POST /vault/import/preview")),
    ("/vault/sources", Api("GET /vault/sources")),
    ("/vault/payments", Api("GET /vault/purchases")),
    ("/vault/{id}", Api("GET /vault/items")),
    ("/tasks", Command("tasks")),
    ("/tasks/board", Command("tasks")),
    ("/tasks/calendar", Command("tasks")),
    ("/tasks/goals", Command("goals")),
    ("/tasks/{id}", Command("tasks done <task>")),
    ("/pages", Command("pages")),
    ("/pages/{id}", Command("pages show <page>")),
    ("/tables", Command("tables")),
    ("/tables/{id}", Command("tables show <table>")),
    (
        "/tables/{id}/views/{view}",
        Command("tables show <table> --view <view>"),
    ),
    ("/tables/{id}/rows/{row}", Api("GET /tables/{id}/rows/{row_id}")),
    ("/calendar", Api("GET /calendar/events")),
    ("/calendar/calls", Command("calls")),
    ("/calendar/day", Api("GET /calendar/events")),
    ("/calendar/day/{date}", Api("GET /calendar/events")),
    ("/calendar/week", Api("GET /calendar/events")),
    ("/calendar/week/{date}", Api("GET /calendar/events")),
    ("/calendar/month", Api("GET /calendar/events")),
    ("/calendar/month/{date}", Api("GET /calendar/events")),
    ("/home", Command("home")),
    ("/home/{id}", Command("home show <home>")),
    ("/automations", Command("automations")),
    ("/automations/{id}", Command("automations show <automation>")),
    ("/automations/{id}/ask", Command("automations ask <automation>")),
    ("/stats", Api("GET /stats")),
    ("/apps", Api("GET /apps/store")),
    ("/apps/installed", Command("apps")),
    ("/apps/updates", Api("GET /apps")),
    ("/apps/drafts/{id}", Api("GET /apps/drafts")),
    ("/apps/{app}", Api("GET /apps")),
    ("/apps/{app}/open", Screen("an app draws its own screen")),
    ("/skills", Api("GET /skills")),
    ("/skills/learned", Api("GET /skills/learning")),
    ("/skills/packs", Command("packs")),
    ("/skills/packs/{word}", Command("packs show <pack>")),
    ("/skills/catalog", Api("GET /skills/catalog")),
    ("/skills/catalog/{app}", Api("GET /skills/catalog")),
    ("/skills/{id}", Api("GET /skills")),
    ("/health", Api("GET /health")),
    ("/account", Command("settings")),
    ("/admin", Command("admin settings")),
    ("/account/general", Command("settings")),
    ("/account/home", Command("settings")),
    ("/account/offered", Command("features")),
    ("/account/overview", Api("GET /oauth/connections")),
    ("/account/home/layouts", Command("settings layouts")),
    ("/account/home/layouts-phone", Command("settings layouts --phone")),
    (
        "/account/home/layouts-phone",
        Command("settings set layout-phone <arrangement>"),
    ),
    (
        "/account/home/layouts-make",
        Command("settings layouts --keep <name> --with <setting=value>"),
    ),
    (
        "/account/security",
        Screen("a passkey and the codes of a second factor are made with a browser"),
    ),
    ("/account/sessions", Api("GET /auth/sessions")),
    ("/account/computers", Command("computer list")),
    ("/account/computers/{id}", Api("GET /computers/{id}/orders")),
    ("/account/people", Command("spaces invitations")),
    ("/account/people", Command("spaces members <space>")),
    ("/account/people", Command("spaces invite <space> <name>")),
    (
        "/account/support",
        Screen(
            "it only has links: https://discord.gg/mxJagshw8j, https://github.com/ndnci/bragnan/issues, https://www.reddit.com/r/bragnan/, https://x.com/bragnan_, https://www.facebook.com/bragnan.agent, https://www.youtube.com/@bragnan_official and, to give to the project, https://github.com/sponsors/ndnci",
        ),
    ),
    ("/account/agent", Api("GET /skills/learning")),
    ("/account/brief", Command("brief")),
    ("/account/models", Api("GET /models/choice")),
    ("/account/voice", Api("GET /voice/settings")),
    ("/account/permissions", Api("GET /tools")),
    ("/account/permissions", Command("checks")),
    ("/account/budgets", Api("GET /budgets")),
    ("/account/workshop", Api("GET /workshop")),
    ("/account/training", Api("GET /trainings")),
    ("/account/training/{id}", Api("GET /trainings/{id}")),
    ("/account/training/taught/{id}", Api("GET /teachings/{id}")),
    ("/account/training/robots/{id}", Api("GET /robots/{id}")),
    ("/account/notifications", Api("GET /notifications/settings")),
    ("/account/email", Api("GET /mail/accounts")),
    ("/account/calendars", Api("GET /calendar/accounts")),
    ("/account/contacts", Command("contacts books")),
    ("/account/bank", Command("bank")),
    ("/account/health-data", Command("health-data")),
    ("/account/addresses", Api("GET /me/addresses")),
    ("/account/chats", Command("chats")),
    ("/account/connections", Api("GET /oauth/connections")),
    ("/account/apis", Api("GET /apis")),
    ("/account/ways-out", Api("GET /ways-out")),
    ("/account/mcp", Api("GET /mcp/servers")),
    ("/account/storage", Api("GET /files/usage")),
    ("/account/drives", Api("GET /drives")),
    ("/account/github", Api("GET /github")),
    ("/account/import", Api("GET /imports")),
    ("/account/import/ssh", Api("GET /imports/remote")),
    ("/account/import/conversations", Api("GET /imports/conversations")),
    (
        "/account/import/conversations/{id}",
        Api("GET /imports/conversations/{id}/messages"),
    ),
    ("/account/backups", Api("GET /backups")),
    ("/admin/members", Api("GET /admin/users")),
    ("/admin/directory", Api("GET /admin/directory")),
    ("/admin/roles", Api("GET /admin/roles")),
    ("/admin/subscription", Api("GET /admin/subscription")),
    ("/admin/autonomy", Api("GET /admin/autonomy")),
    ("/admin/instance", Command("admin settings")),
    ("/admin/instance", Api("GET /admin/sandbox/machines")),
    (
        "/admin/sign-in-protection",
        Command("admin settings sign_in_tries"),
    ),
    ("/admin/sign-in-protection", Command("admin settings robot_check")),
    ("/admin/sign-in-protection", Api("GET /admin/sign-in-protection")),
    ("/admin/sign-on", Command("admin settings oidc")),
    ("/admin/sign-on", Command("admin settings saml")),
    ("/admin/sign-on", Command("admin settings ldap")),
    ("/admin/audit", Api("GET /admin/audit")),
    ("/admin/providers", Api("GET /providers")),
    ("/admin/limits", Command("admin settings limits")),
    ("/admin/local-models", Api("GET /admin/local-models")),
    ("/admin/voices", Command("admin settings dictation")),
    ("/admin/voices", Api("GET /voice/local")),
    ("/admin/memory", Api("GET /admin/embeddings")),
    ("/admin/apps", Api("GET /admin/apps/policy")),
    ("/admin/kits", Api("GET /admin/kits")),
    ("/admin/features", Command("features")),
    ("/admin/services", Command("admin settings services")),
    ("/admin/chat-apps", Command("admin settings messaging")),
    ("/admin/github-app", Api("GET /admin/github")),
    ("/admin/domains", Api("GET /admin/domains")),
    ("/admin/address-domain", Api("GET /admin/addresses")),
    ("/admin/outgoing", Api("GET /admin/outgoing-email")),
    ("/admin/server", Api("GET /admin/server")),
    ("/admin/work", Command("admin work")),
    ("/admin/locations", Api("GET /admin/storage")),
    ("/admin/retention", Command("admin settings limits")),
    ("/admin/network", Command("admin settings network")),
    ("/admin/shared-ways-out", Api("GET /ways-out")),
    ("/admin/terminal", Api("GET /admin/terminal")),
    ("/admin/updates", Api("GET /admin/updates")),
    ("/admin/updates/versions", Command("versions")),
    ("/login", Command("pair")),
    (
        "/setup",
        Screen("the first account is made before a computer can be paired"),
    ),
    ("/invite", Screen("an invitation opens in a browser")),
    ("/import", Screen("it shows the text another app shares")),
    ("/connect", Command("pair")),
    ("/shared", Screen("a shared answer opens in a browser")),
    ("/p/{address}", Command("apps web")),
    ("/page/{address}", Command("pages web")),
];

/// Said for a screen, on one line.
pub fn said(way: Way) -> String {
    match way {
        Command(c) => format!("bragnan {c}"),
        Api(c) => format!("bragnan api {c}"),
        Screen(why) => format!("bragnan open … ({why})"),
    }
}

/// The address of a screen named by a word or two, or of one written whole.
pub fn address(said: &str) -> Result<String> {
    let said = said.trim();
    if said.is_empty() || said == "/" {
        return Ok("/".into());
    }
    if said.starts_with('/') {
        let path = said.split(['?', '#']).next().unwrap_or(said);
        let safe = !path.contains("//")
            && !path.contains("..")
            && !path.contains('\\')
            && !path.contains(char::is_whitespace);
        return if safe {
            Ok(path.to_owned())
        } else {
            Err(anyhow::anyhow!("this is not a screen of the app"))
        };
    }
    let words = said.to_lowercase().replace([' ', '_'], "-");
    let words = if words == "settings" {
        "account".to_owned()
    } else {
        words
    };
    let open = || PLACES.iter().map(|p| p.0).filter(|p| !p.contains('{'));
    let ends = |p: &&str| p.rsplit('/').next() == Some(words.as_str());
    // The shortest is the closest: `memory` is the screen, not its settings.
    if let Some(one) = open().filter(ends).min_by_key(|p| p.matches('/').count()) {
        return Ok(one.to_owned());
    }
    let near: Vec<&str> = open().filter(|p| p.contains(&words)).collect();
    match near.as_slice() {
        [one] => Ok((*one).to_owned()),
        [] => bail!("no screen has this name: bragnan places lists them"),
        several => bail!("which one? {}", several.join(", ")),
    }
}

/// Opens an address in the person's browser; false when there is none here.
pub fn open(url: &str) -> Result<bool> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let quiet = std::process::Stdio::null;
    match std::process::Command::new(program)
        .arg(url)
        .stdout(quiet())
        .stderr(quiet())
        .status()
    {
        Ok(status) => Ok(status.success()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).context("the browser could not be opened"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_screen_has_its_way_here() {
        let app: Value = serde_json::from_str(include_str!("../../../contracts/app-routes.json")).unwrap();
        let screens: Vec<&str> = app["paths"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        let ours: Vec<&str> = PLACES.iter().map(|p| p.0).collect();
        let missing: Vec<_> = screens.iter().filter(|s| !ours.contains(s)).collect();
        assert!(
            missing.is_empty(),
            "say how these are done in a terminal (AGENTS.md, rule 13): {missing:?}"
        );
        let gone: Vec<_> = ours.iter().filter(|o| !screens.contains(o)).collect();
        assert!(gone.is_empty(), "no longer in the app: {gone:?}");
    }

    #[test]
    fn every_way_works() {
        let api: Value = serde_json::from_str(include_str!("../../../packages/sdk/openapi.json")).unwrap();
        for (screen, way) in PLACES {
            match way {
                Way::Api(call) => {
                    let (method, path) = call.split_once(' ').unwrap();
                    let path = format!("/api/v1{}", path.split('?').next().unwrap());
                    let there = &api["paths"][&path][method.to_lowercase()];
                    assert!(there.is_object(), "{screen}: the API has no {call}");
                }
                Way::Command(command) => {
                    // Each `<word>` is one argument.
                    let words = std::iter::once("bragnan").chain(command.split(' '));
                    let read = <crate::Cli as clap::Parser>::try_parse_from(words);
                    assert!(
                        read.is_ok(),
                        "{screen}: {command}: {:?}",
                        read.err().map(|e| e.to_string())
                    );
                }
                Way::Screen(why) => assert!(!why.is_empty()),
            }
        }
    }

    #[test]
    fn a_screen_is_named_in_words() {
        assert_eq!(address("files").unwrap(), "/files");
        assert_eq!(address("memory").unwrap(), "/memory");
        assert_eq!(address("settings").unwrap(), "/account");
        assert_eq!(address("Local models").unwrap(), "/admin/local-models");
        assert_eq!(address("/tasks/board").unwrap(), "/tasks/board");
        assert_eq!(address("").unwrap(), "/");
        for bad in ["//evil.example", "/a/../b", "nowhere", "/a b"] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }
}
