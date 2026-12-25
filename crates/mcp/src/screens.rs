//! The screens of servers (MCP Apps, `io.modelcontextprotocol/ui`, ADR-0165): a tool may name a page its server
//! has, which shows the result of the tool and may call the server's tools again.
//!
//! The page is the server's own code: it is never part of Bragnan's pages. It is served alone, in an origin of
//! its own, under a policy made here from what the server declared, and it never gets a cookie, a key or
//! anything of the conversation: only the arguments and the result of the call it was made for.

use base64::{Engine, engine::general_purpose::STANDARD};
use bragnan_core::error::Error;
use bragnan_db::{Scope, Tx, db_err, sqlx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

/// The switch of the instance (`contracts/features.json`).
pub const FEATURE: &str = "mcp_screens";

/// The name of the extension, in what a client says it can do.
pub const EXTENSION: &str = "io.modelcontextprotocol/ui";
/// The only kind of page there is.
pub const MIME: &str = "text/html;profile=mcp-app";
/// Largest page kept: many come with everything they need in one file.
pub const MAX_PAGE: usize = 2 * 1024 * 1024;
/// Largest call kept for a screen, its arguments and its result together.
pub const MAX_CALL: usize = 512 * 1024;
const MAX_URI: usize = 500;
/// Addresses one page may declare, of each kind.
const MAX_SITES: usize = 20;

/// What a client that shows screens says about itself.
pub fn capability() -> Value {
    json!({ "mimeTypes": [MIME] })
}

/// The address of a page, when it is one.
pub fn page_uri(raw: &str) -> Option<String> {
    let fits = raw.len() <= MAX_URI
        && raw.strip_prefix("ui://").is_some_and(|rest| !rest.is_empty())
        && raw.bytes().all(|b| (0x21..=0x7e).contains(&b));
    fits.then(|| raw.to_owned())
}

/// The sites a page may use, as its server declared them. Nothing declared: none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sites {
    /// It may read from them, and send to them.
    #[serde(default)]
    pub connect: Vec<String>,
    /// Its scripts, styles, pictures, fonts and sounds may come from them.
    #[serde(default)]
    pub resources: Vec<String>,
    /// It may show their pages inside it.
    #[serde(default)]
    pub frames: Vec<String>,
}

impl Sites {
    fn read(csp: &Value) -> Self {
        let list = |name: &str, sockets: bool| -> Vec<String> {
            csp[name]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| site(s.as_str()?, sockets))
                .take(MAX_SITES)
                .collect()
        };
        Self {
            connect: list("connectDomains", true),
            resources: list("resourceDomains", false),
            frames: list("frameDomains", false),
        }
    }

    /// The policy the page is served under. It has no origin of its own in a browser (`sandbox`, without
    /// `allow-same-origin`): no cookie, no storage, nothing of the page around it.
    pub fn policy(&self) -> String {
        let with = |words: &str, sites: &[String]| -> String {
            std::iter::once(words.to_owned())
                .filter(|w| !w.is_empty())
                .chain(sites.iter().cloned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let or_none = |sites: &[String]| {
            if sites.is_empty() {
                "'none'".to_owned()
            } else {
                sites.join(" ")
            }
        };
        format!(
            "default-src 'none'; script-src {}; style-src {}; img-src {}; font-src {}; media-src {}; \
             connect-src {}; frame-src {}; object-src 'none'; base-uri 'none'; form-action 'none'; \
             frame-ancestors 'self'; sandbox allow-scripts allow-forms",
            with("'unsafe-inline'", &self.resources),
            with("'unsafe-inline'", &self.resources),
            with("data: blob:", &self.resources),
            with("data:", &self.resources),
            with("data: blob:", &self.resources),
            or_none(&self.connect),
            or_none(&self.frames),
        )
    }
}

/// One site of a policy: `https://` (or `wss://`), a public name, perhaps all of its sub-domains, perhaps a
/// port. Anything else is left out: a word of a policy, a path, an address of the network at home.
fn site(raw: &str, sockets: bool) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/').to_ascii_lowercase();
    let (scheme, rest) = raw.split_once("://")?;
    if scheme != "https" && !(sockets && scheme == "wss") {
        return None;
    }
    let (host, port) = match rest.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (rest, None),
    };
    if port.is_some_and(|p| p.parse::<u16>().is_err()) {
        return None;
    }
    let name = host.strip_prefix("*.").unwrap_or(host);
    let labels: Vec<&str> = name.split('.').collect();
    let named = name.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|l| {
            (1..=63).contains(&l.len())
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
        // The end of an address in numbers is a number; the others are names of a network at home.
        && labels.last().is_some_and(|l| {
            l.bytes().any(|b| b.is_ascii_alphabetic())
                && !matches!(*l, "local" | "localhost" | "internal" | "lan" | "home" | "arpa")
        });
    named.then_some(raw)
}

/// A page, as its server gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub uri: String,
    pub html: String,
    pub sites: Sites,
    /// Whether it wants a frame drawn around it, when it says so.
    pub border: Option<bool>,
}

/// The page in the answer to `resources/read`. `None`: there is none, or not one that can be shown.
pub fn page_of(result: &Value, uri: &str) -> Option<Page> {
    let part = result["contents"].as_array()?.iter().find(|c| {
        c["uri"].as_str() == Some(uri)
            && c["mimeType"]
                .as_str()
                .is_some_and(|m| m.replace(' ', "").eq_ignore_ascii_case(MIME))
    })?;
    let html = match (part["text"].as_str(), part["blob"].as_str()) {
        (Some(text), _) => text.to_owned(),
        (None, Some(blob)) => String::from_utf8(STANDARD.decode(blob).ok()?).ok()?,
        (None, None) => return None,
    };
    if html.trim().is_empty() || html.len() > MAX_PAGE || html.contains('\0') {
        return None;
    }
    let ui = &part["_meta"]["ui"];
    Some(Page {
        uri: uri.to_owned(),
        html,
        sites: Sites::read(&ui["csp"]),
        border: ui["prefersBorder"].as_bool(),
    })
}

/// The call a screen shows.
pub struct Shown<'a> {
    pub server_id: Uuid,
    pub run_id: Uuid,
    pub tool: &'a str,
    pub arguments: &'a Value,
    /// The result, whole: `content`, `structuredContent` and `_meta`, which is for the screen.
    pub result: &'a Value,
}

/// Keeps a page and the call it shows; gives the id of the screen. `None` when the call is too large, or holds
/// what the database cannot: the answer then has its text alone.
pub async fn keep(tx: &mut Tx, scope: Scope, page: &Page, shown: &Shown<'_>) -> Result<Option<Uuid>, Error> {
    let size = |v: &Value| serde_json::to_string(v).map_or(usize::MAX, |t| t.len());
    if size(shown.arguments).saturating_add(size(shown.result)) > MAX_CALL
        || [shown.arguments, shown.result]
            .iter()
            .any(|v| v.to_string().contains("\\u0000"))
    {
        return Ok(None);
    }
    // One page for each address of a server: its last version, which every answer that shows it uses.
    sqlx::query(
        "INSERT INTO mcp_pages (server_id, uri, tenant_id, user_id, html, sites, border)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         ON CONFLICT (server_id, uri) DO UPDATE
             SET html = EXCLUDED.html, sites = EXCLUDED.sites, border = EXCLUDED.border, updated_at = now()
             WHERE (mcp_pages.html, mcp_pages.sites, mcp_pages.border)
                 IS DISTINCT FROM (EXCLUDED.html, EXCLUDED.sites, EXCLUDED.border)",
    )
    .bind(shown.server_id)
    .bind(&page.uri)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(&page.html)
    .bind(sqlx::types::Json(&page.sites))
    .bind(page.border)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO mcp_screens (id, tenant_id, user_id, run_id, server_id, uri, tool, arguments, result)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(id)
    .bind(scope.tenant_id)
    .bind(scope.user_id)
    .bind(shown.run_id)
    .bind(shown.server_id)
    .bind(&page.uri)
    .bind(shown.tool)
    .bind(shown.arguments)
    .bind(shown.result)
    .execute(&mut **tx)
    .await
    .map_err(db_err)?;
    Ok(Some(id))
}

/// A screen of an answer, without its page.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Screen {
    pub id: Uuid,
    pub server_id: Uuid,
    pub server_name: String,
    /// The tool of the server that was called, as the server names it.
    pub tool: String,
    pub arguments: Value,
    pub result: Value,
    pub sites: sqlx::types::Json<Sites>,
    pub border: Option<bool>,
}

/// One of the person's own; not found when it is somebody else's, or its server was removed.
pub async fn get(tx: &mut Tx, id: Uuid) -> Result<Screen, Error> {
    sqlx::query_as(
        "SELECT s.id, s.server_id, m.name AS server_name, s.tool, s.arguments, s.result, p.sites, p.border
         FROM mcp_screens s
         JOIN mcp_servers m ON m.id = s.server_id
         JOIN mcp_pages p ON p.server_id = s.server_id AND p.uri = s.uri
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)
}

/// The page of a screen and the policy it is served under.
pub async fn page(tx: &mut Tx, id: Uuid) -> Result<(String, String), Error> {
    let (html, sites): (String, sqlx::types::Json<Sites>) = sqlx::query_as(
        "SELECT p.html, p.sites FROM mcp_screens s
         JOIN mcp_pages p ON p.server_id = s.server_id AND p.uri = s.uri
         WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)?
    .ok_or_else(Error::not_found)?;
    Ok((html, sites.0.policy()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn only_public_sites_enter_a_policy() {
        assert_eq!(
            site("https://CDN.example.org/", false).as_deref(),
            Some("https://cdn.example.org")
        );
        assert_eq!(
            site("https://*.example.org:8443", false).as_deref(),
            Some("https://*.example.org:8443")
        );
        assert_eq!(
            site("wss://live.example.org", true).as_deref(),
            Some("wss://live.example.org")
        );
        for bad in [
            "*",
            "https:",
            "https://*",
            "http://example.org",
            "wss://live.example.org",
            "https://example.org/path",
            "https://example.org; script-src *",
            "https://example.org 'unsafe-eval'",
            "https://localhost",
            "https://192.168.1.10",
            "https://[::1]",
            "https://nas.local",
            "https://example.org:port",
            "'self'",
            "data:",
        ] {
            assert_eq!(site(bad, false), None, "{bad}");
        }
    }

    #[test]
    fn a_page_reaches_nothing_unless_it_says_so() {
        let shut = Sites::default().policy();
        assert!(shut.contains("default-src 'none'; script-src 'unsafe-inline';"));
        assert!(shut.contains("connect-src 'none'; frame-src 'none';"));
        assert!(shut.ends_with("sandbox allow-scripts allow-forms"));
        assert!(!shut.contains("allow-same-origin") && !shut.contains("'self';  "));

        let open = Sites::read(&json!({
            "connectDomains": ["https://api.example.org", "javascript:alert(1)"],
            "resourceDomains": ["https://cdn.example.org"],
        }));
        let policy = open.policy();
        assert!(policy.contains("connect-src https://api.example.org;"));
        assert!(policy.contains("script-src 'unsafe-inline' https://cdn.example.org;"));
        assert!(policy.contains("frame-src 'none';"));
        assert!(!policy.contains("javascript"));
    }

    #[test]
    fn a_page_is_the_one_that_was_asked_for() {
        let uri = "ui://tables/plan";
        let read = |part: Value| page_of(&json!({ "contents": [part] }), uri);
        let page = read(json!({ "uri": uri, "mimeType": MIME, "text": "<p>Plan</p>",
            "_meta": { "ui": { "prefersBorder": true } } }))
        .unwrap();
        assert_eq!((page.html.as_str(), page.border), ("<p>Plan</p>", Some(true)));
        let blob = STANDARD.encode("<p>Plan</p>");
        let spaced = "text/html; profile=mcp-app";
        assert!(read(json!({ "uri": uri, "mimeType": spaced, "blob": blob })).is_some());
        for bad in [
            json!({ "uri": "ui://tables/other", "mimeType": MIME, "text": "<p>Plan</p>" }),
            json!({ "uri": uri, "mimeType": "text/html", "text": "<p>Plan</p>" }),
            json!({ "uri": uri, "mimeType": MIME }),
            json!({ "uri": uri, "mimeType": MIME, "text": "  " }),
            json!({ "uri": uri, "mimeType": MIME, "text": "x".repeat(MAX_PAGE + 1) }),
        ] {
            assert_eq!(read(bad), None);
        }
    }

    #[test]
    fn addresses_of_pages() {
        assert!(page_uri("ui://tables/plan").is_some());
        for bad in ["https://x/plan", "ui://", "ui://a b", "file:///etc/passwd"] {
            assert_eq!(page_uri(bad), None, "{bad}");
        }
    }
}
