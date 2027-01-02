//! What each address of the API asks of the role of who calls it (ADR-0096). One list, read by
//! the `Authed` extractor before any handler runs. Handlers only check what depends on the
//! request itself (a shared provider or one's own, an invitation to the instance or to a space),
//! and the database checks everything again.
//!
//! Without a line, reading asks for nothing (people only see what is theirs or shared with them)
//! and anything else asks for `write`.

use bragnan_core::Error;
use bragnan_core::access::{Capabilities, Capability as C};
use bragnan_core::error::ErrorKind;
use bragnan_core::features::On as Switches;
use http::Method;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    Nothing,
    One(C),
    Any(&'static [C]),
}

impl Needs {
    pub fn check(self, has: Capabilities) -> Result<(), Error> {
        match self {
            Needs::Nothing => Ok(()),
            Needs::One(c) => has.require(c),
            Needs::Any(list) if list.iter().any(|c| has.has(*c)) => Ok(()),
            Needs::Any(list) => Err(list.first().copied().unwrap_or(C::Owners).refusal()),
        }
    }
}

/// Which calls of an address a line is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    All,
    Write,
    Post,
    Delete,
}

impl On {
    fn covers(self, m: &Method) -> bool {
        match self {
            On::All => true,
            On::Write => writes(m),
            On::Post => *m == Method::POST,
            On::Delete => *m == Method::DELETE,
        }
    }
}

fn writes(m: &Method) -> bool {
    !matches!(*m, Method::GET | Method::HEAD | Method::OPTIONS)
}

use Needs::{Any, Nothing, One};
use On::{All, Delete, Post, Write};

/// An address without `/api/v1`, as the router writes it; a line also covers what is under it.
/// The first line that fits decides.
const LINES: &[(On, &str, Needs)] = &[
    // ── To run the instance ──
    (All, "/admin/users", One(C::People)),
    (All, "/admin/directory", One(C::People)),
    (Write, "/admin/roles", One(C::Roles)),
    (All, "/admin/roles", Any(&[C::Roles, C::People])),
    (All, "/admin/audit", One(C::Audit)),
    (All, "/admin/local-models", One(C::Models)),
    (All, "/admin/models", One(C::Models)),
    (All, "/admin/embeddings", One(C::Models)),
    (Write, "/voice/local", One(C::Models)),
    (All, "/admin/currency", One(C::Limits)),
    (All, "/admin/agents/halt", One(C::Features)),
    // Whoever adds a machine has programs and what they read go there.
    (Write, "/admin/sandbox/machines", One(C::Server)),
    (All, "/admin/sandbox/machines", Any(&[C::Server, C::Features])),
    (All, "/admin/sandbox", One(C::Features)),
    (All, "/admin/features", One(C::Features)),
    (All, "/admin/kits", One(C::Features)),
    (All, "/admin/autonomy", One(C::Features)),
    (All, "/admin/apps", One(C::Apps)),
    (All, "/registry/submissions/{id}/review", One(C::Apps)),
    (All, "/registry/submissions/{id}/unpublish", One(C::Apps)),
    (All, "/admin/github", One(C::Connections)),
    (All, "/admin/outgoing-email", One(C::Connections)),
    (All, "/admin/addresses", One(C::Connections)),
    (All, "/admin/domains", One(C::Connections)),
    // Which settings depends on the role too: the handlers check each one.
    (
        All,
        "/admin/settings",
        Any(&[C::Server, C::Connections, C::Models, C::Features]),
    ),
    (All, "/admin/platform", One(C::Server)),
    (All, "/admin/server", One(C::Server)),
    (All, "/admin/terminal", One(C::Server)),
    (All, "/admin/sign-in-protection", One(C::Server)),
    (All, "/admin/install-count", One(C::Server)),
    (All, "/admin/work", One(C::Server)),
    (All, "/admin/storage", One(C::Server)),
    (All, "/admin/updates", One(C::Server)),
    (All, "/admin/diagnostics", One(C::Server)),
    (All, "/admin/vault/rotate", One(C::Server)),
    (All, "/admin/health/recheck", One(C::Server)),
    (All, "/admin/health/checks", One(C::Server)),
    // Closing one's own doors needs no right.
    (Post, "/health/own-access/close", Nothing),
    (All, "/admin/subscription", One(C::Owners)),
    // Nothing of the instance is open because a line was forgotten.
    (All, "/admin", One(C::Owners)),
    // ── One's own account, and what stops something: always ──
    (Post, "/me/tokens", One(C::Api)),
    (Post, "/me/addresses", One(C::Connect)),
    (Write, "/me/brief", One(C::Automations)),
    (All, "/me", Nothing),
    (All, "/auth", Nothing),
    (All, "/invitations/accept", Nothing),
    (All, "/invitations/preview", Nothing),
    (All, "/shared/answer", Nothing),
    (All, "/shared/app", Nothing),
    (All, "/shared/page", Nothing),
    (All, "/shared/page-picture", Nothing),
    (All, "/notifications", Nothing),
    (All, "/agent/halt", Nothing),
    (All, "/tools/{name}/policy", Nothing),
    (All, "/tool-grants/{id}", Nothing),
    (All, "/feature-requests", Nothing),
    // Asking the administrators for one.
    (All, "/features", Nothing),
    // Their own; for those of others, the handlers and the database ask what each one is about.
    (All, "/proposals", Nothing),
    (All, "/subjects/{id}/read", Nothing),
    (All, "/runs/{id}/cancel", Nothing),
    (All, "/runs/{id}/pause", Nothing),
    (All, "/runs/{id}/conclude", Nothing),
    (All, "/runs/{id}/limits", One(C::Ask)),
    (All, "/runs/{id}/seen", Nothing),
    (All, "/runs/{id}/version", Nothing),
    (Write, "/runs/{id}/compare", One(C::Ask)),
    // What the assistant may read or change through an API is decided there, for what its answers do too.
    (All, "/runs/{id}/live", Nothing),
    (All, "/runs/{id}/press", One(C::Write)),
    (All, "/runs/{id}/app", Nothing),
    (All, "/apps/{app_id}/live", Nothing),
    (All, "/apps/{app_id}/press", One(C::Write)),
    (Write, "/apps/{app_id}/connections/{name}", One(C::Connect)),
    // Taking it off the web needs no right: putting it there does.
    (Delete, "/apps/{app_id}/public", Nothing),
    (Write, "/apps/{app_id}/public", One(C::ShareLinks)),
    (Delete, "/pages/{id}/public", Nothing),
    (Write, "/pages/{id}/public", One(C::ShareLinks)),
    // A page somebody shared with them: taking it off their list needs no right.
    (All, "/pages/{id}/leave", Nothing),
    (All, "/runs/board/{card}", Nothing),
    (All, "/private-requests", Nothing),
    // ── Reading, whatever the method ──
    (All, "/memory/search", Nothing),
    (All, "/memory/export", Nothing),
    (All, "/workspaces/{id}/knowledge/search", Nothing),
    (All, "/files/{id}/url", Nothing),
    (All, "/vault/items/{id}/reveal", Nothing),
    (All, "/vault/items/{id}/code", Nothing),
    (All, "/vault/export", Nothing),
    // ── To use Bragnan ──
    (All, "/runs/{id}/browser", One(C::Browser)),
    (Write, "/browser", One(C::Browser)),
    (Write, "/runs/{id}/topic", One(C::Write)),
    (Post, "/runs/{id}/links", One(C::ShareLinks)),
    (Delete, "/runs/{id}", Nothing),
    (Write, "/runs", One(C::Ask)),
    (Write, "/approvals", One(C::Ask)),
    // Pausing one, or giving it up, is always possible.
    // Whoever may no longer have calls joined still makes the assistant leave, and tidies the list.
    (Delete, "/attended-calls", Nothing),
    (Write, "/attended-calls", Nothing),
    (Delete, "/goals", Nothing),
    (Post, "/goals", One(C::Automations)),
    (Write, "/goals", One(C::Ask)),
    (Write, "/voice/interpret", One(C::Ask)),
    (Write, "/voice/speak", One(C::Ask)),
    (Write, "/voice/talks", One(C::Ask)),
    (Write, "/voice/transcribe", One(C::Ask)),
    (Write, "/mcp/servers/{id}/accept", One(C::Connect)),
    // Disconnecting is always possible.
    (Delete, "/mcp/servers", Nothing),
    (Delete, "/mail/accounts", Nothing),
    (Delete, "/calendar/accounts", Nothing),
    (Delete, "/contacts/accounts", Nothing),
    (Delete, "/bank", Nothing),
    (Delete, "/health-data", Nothing),
    (Delete, "/drives/{id}", Nothing),
    (Delete, "/ways-out", Nothing),
    (Delete, "/oauth/connections", Nothing),
    (Delete, "/chats", Nothing),
    (Delete, "/apis", Nothing),
    (Delete, "/github", Nothing),
    // A computer that follows orders: its own routes, that only its session opens.
    (All, "/computer", Nothing),
    (Write, "/computers", One(C::Connect)),
    (Delete, "/providers", Nothing),
    (Delete, "/card-issuers", Nothing),
    (Delete, "/files/links", Nothing),
    (Write, "/mcp/servers", One(C::Connect)),
    (Write, "/mail/accounts", One(C::Connect)),
    (Write, "/calendar/accounts", One(C::Connect)),
    (Write, "/contacts", One(C::Connect)),
    (Write, "/bank", One(C::Connect)),
    (Write, "/health-data", One(C::Connect)),
    (Write, "/drives", One(C::Connect)),
    // Those of the instance ask for more: the handlers check it.
    (Write, "/ways-out", Any(&[C::Connect, C::Server])),
    // A check only ever holds the assistant back; those of the instance ask for more, in the handler.
    (Write, "/checks", Nothing),
    (Write, "/oauth", One(C::Connect)),
    (Write, "/chats", One(C::Connect)),
    (Write, "/apis", One(C::Connect)),
    (Write, "/github", One(C::Connect)),
    // Other apps act through the tools of the assistant.
    (All, "/mcp", One(C::Ask)),
    (All, "/openai", One(C::Ask)),
    (Write, "/providers", Any(&[C::OwnModels, C::Models])),
    (Write, "/models/prices", Any(&[C::OwnModels, C::Models])),
    (Write, "/automations", One(C::Automations)),
    (Write, "/kept-texts", One(C::Automations)),
    (Write, "/workshop", One(C::Workshop)),
    (Post, "/apps/drafts/{id}/publish", One(C::Publish)),
    (Post, "/apps/drafts/{id}/submit", One(C::Publish)),
    (Post, "/skills/{id}/publish", One(C::Publish)),
    (Post, "/files/{id}/links", One(C::ShareLinks)),
    (All, "/issued-cards/{id}/close", Nothing),
    (Write, "/card-issuers", One(C::Cards)),
    (Delete, "/vault/purchase-rules", Nothing),
    (Write, "/vault/purchase-rules", One(C::Payments)),
    (Write, "/invitations", Any(&[C::Write, C::People])),
    (Write, "/budgets", Any(&[C::Write, C::Limits])),
];

fn under(path: &str, line: &str) -> bool {
    path.strip_prefix(line)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What `method` on the route `template` (as the router writes it) asks for.
pub fn needs(method: &Method, template: &str) -> Needs {
    let path = template.strip_prefix("/api/v1").unwrap_or(template);
    LINES
        .iter()
        .find(|(on, line, _)| under(path, line) && on.covers(method))
        .map(|(_, _, n)| *n)
        .unwrap_or(if writes(method) { One(C::Write) } else { Nothing })
}

/// Refuses to add or change something of a feature this instance does not offer (ADR-0238). What is left of it is
/// still read and removed.
pub fn offered(method: &Method, template: &str, switches: &Switches) -> Result<(), Error> {
    if !writes(method) || *method == Method::DELETE {
        return Ok(());
    }
    match switches.closed(template.strip_prefix("/api/v1").unwrap_or(template)) {
        None => Ok(()),
        Some(f) => Err(Error::new(
            ErrorKind::Forbidden,
            format!("{} is turned off on this instance.", f.name),
        )),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use utoipa::OpenApi;

    /// Every call the API describes.
    fn calls() -> Vec<(Method, String)> {
        let doc = serde_json::to_value(crate::openapi::ApiDoc::openapi()).unwrap();
        let mut out = vec![];
        for (path, item) in doc["paths"].as_object().unwrap() {
            for m in ["get", "post", "put", "patch", "delete"] {
                if item.get(m).is_some() {
                    out.push((m.to_uppercase().parse().unwrap(), path.clone()));
                }
            }
        }
        out
    }

    #[test]
    fn what_a_feature_closes_is_an_address_of_the_api() {
        let calls = calls();
        let off = Switches::read(|_| Some("off".into())).unwrap();
        for f in bragnan_core::features::own() {
            for line in &f.paths {
                let mut under = calls.iter().filter(|(m, p)| {
                    writes(m) && *m != Method::DELETE && self::under(p.trim_start_matches("/api/v1"), line)
                });
                assert!(under.clone().count() > 0, "{}: nothing is added at {line}", f.id);
                assert!(under.all(|(m, p)| offered(m, p, &off).is_err()), "{line}");
            }
        }
        assert!(offered(&Method::GET, "/api/v1/github", &off).is_ok());
        assert!(offered(&Method::DELETE, "/api/v1/ways-out/{id}", &off).is_ok());
        assert!(offered(&Method::POST, "/api/v1/runs", &off).is_ok());
    }

    #[test]
    fn every_administration_call_asks_for_a_capability_of_administration() {
        let admin: Vec<_> = calls()
            .into_iter()
            .filter(|(_, p)| p.starts_with("/api/v1/admin"))
            .collect();
        assert!(admin.len() > 80);
        for (m, p) in admin {
            let ok = match needs(&m, &p) {
                // `owners` is the line for what has none: what is really theirs has a line that says so.
                One(C::Owners) => LINES.iter().any(|(on, line, _)| {
                    *line != "/admin" && under(p.trim_start_matches("/api/v1"), line) && on.covers(&m)
                }),
                One(c) => c.administration(),
                Any(list) => list.iter().all(|c| c.administration()),
                Nothing => false,
            };
            assert!(ok, "{m} {p} has no line of its own");
        }
    }

    #[test]
    fn every_line_is_about_a_call_that_exists_and_is_reached() {
        let calls = calls();
        for (i, (on, line, _)) in LINES.iter().enumerate() {
            if *line == "/admin" {
                continue;
            }
            let used = calls.iter().any(|(m, p)| {
                let path = p.strip_prefix("/api/v1").unwrap_or(p);
                LINES.iter().position(|(o, l, _)| under(path, l) && o.covers(m)) == Some(i)
            });
            assert!(used, "{on:?} {line} decides nothing");
        }
    }

    #[test]
    fn someone_who_may_do_nothing_only_reads() {
        let none = Capabilities::default();
        let allowed = |m: Method, p: &str| needs(&m, p).check(none).is_ok();
        assert!(allowed(Method::GET, "/api/v1/files"));
        assert!(allowed(Method::PATCH, "/api/v1/me"));
        assert!(allowed(Method::DELETE, "/api/v1/mail/accounts/{id}"));
        assert!(allowed(Method::POST, "/api/v1/runs/{id}/cancel"));
        for (m, p) in [
            (Method::POST, "/api/v1/runs"),
            (Method::POST, "/api/v1/files/upload"),
            (Method::POST, "/api/v1/me/tokens"),
            (Method::DELETE, "/api/v1/files/{id}"),
            (Method::GET, "/api/v1/admin/users"),
            (Method::GET, "/api/v1/administration"),
            (Method::POST, "/api/v1/something/new"),
        ] {
            assert_eq!(
                allowed(m.clone(), p),
                m == Method::GET && !p.contains("/admin/"),
                "{m} {p}"
            );
        }
    }
}
