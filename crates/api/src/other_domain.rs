//! Calls that come by another domain of the instance than the main one (ADR-0265): the former main domain still
//! answers the services and the devices that were given it, and remembers which ones, so that an administrator knows
//! what is left to change.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::Response;
use bragnan_channels::Channel;

use crate::routes::domains::main_host;
use crate::state::AppState;

/// How long an answer about a name is kept: anybody can send any name.
const KEPT: Duration = Duration::from_secs(60);
const NAMES: usize = 500;
/// The same thing is noted once in this time.
const NOTED_EVERY: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct OtherDomains {
    names: Mutex<HashMap<String, (Instant, bool)>>,
    noted: Mutex<HashMap<(String, String), Instant>>,
}

impl OtherDomains {
    fn known(&self, name: &str) -> Option<bool> {
        let names = self.names.lock().ok()?;
        names
            .get(name)
            .filter(|(at, _)| at.elapsed() < KEPT)
            .map(|(_, ours)| *ours)
    }

    fn keep(&self, name: String, ours: bool) {
        if let Ok(mut names) = self.names.lock() {
            if names.len() >= NAMES {
                names.clear();
            }
            names.insert(name, (Instant::now(), ours));
        }
    }

    /// Whether it is time to note it again. The names are those of the instance and the words those of [`what`]: few.
    fn due(&self, domain: &str, what: &str) -> bool {
        let Ok(mut noted) = self.noted.lock() else {
            return false;
        };
        let key = (domain.to_owned(), what.to_owned());
        if noted.get(&key).is_some_and(|at| at.elapsed() < NOTED_EVERY) {
            return false;
        }
        noted.insert(key, Instant::now());
        true
    }
}

/// The name that was called, when it is a verified domain of this instance other than the main one. What is no domain
/// of the instance is somebody's invention, or a name of the inside.
pub async fn called(state: &AppState, headers: &HeaderMap) -> Option<String> {
    let said = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))?
        .to_str()
        .ok()?;
    let name = said
        .split(',')
        .next()?
        .trim()
        .split(':')
        .next()?
        .to_ascii_lowercase();
    let main = main_host(state);
    if name.is_empty() || name.len() > bragnan_core::hostname::MAX_NAME || name == main {
        return None;
    }
    let ours = match state.other_domains.known(&name) {
        Some(ours) => ours,
        None => {
            let ours = bragnan_domains::is_served(state.db.system(), &name, &main)
                .await
                .ok()?;
            state.other_domains.keep(name.clone(), ours);
            ours
        }
    };
    ours.then_some(name)
}

/// Who calls, in a word of the code; nothing for a page a browser still had open.
fn what(method: &Method, path: &str, headers: &HeaderMap) -> Option<String> {
    let path = path.strip_prefix("/api/v1/")?;
    if let Some(rest) = path.strip_prefix("channels/") {
        let channel = rest.strip_suffix("/webhook").and_then(Channel::parse)?;
        return Some(format!("chat_{}", channel.as_str()));
    }
    let known = [
        ("hooks/", "hooks"),
        ("github/webhook", "github"),
        ("relaynest/", "mail"),
        ("scim/", "scim"),
        ("openai/", "programs"),
    ];
    if let Some((_, what)) = known.iter().find(|(start, _)| path.starts_with(start)) {
        return Some((*what).to_owned());
    }
    // A device or a program says who it is in this header; a browser has a cookie.
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    match token {
        Some(t) if t.starts_with(bragnan_identity::api_tokens::PREFIX) => Some("programs".into()),
        Some(_) => Some("devices".into()),
        None if path == "auth/refresh" && method == Method::POST => Some("devices".into()),
        None => None,
    }
}

/// Notes what came by another domain; it is answered as if it had come by the main one.
pub async fn note(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let what = what(req.method(), req.uri().path(), req.headers());
    let domain = match what {
        Some(_) => called(&state, req.headers()).await,
        None => None,
    };
    let res = next.run(req).await;
    // A refused call says nothing sure of who made it.
    if let (Some(domain), Some(what), true) = (domain, what, !res.status().is_client_error())
        && state.other_domains.due(&domain, &what)
        && let Err(e) = bragnan_domains::moves::note(state.db.system(), &domain, &what).await
    {
        tracing::warn!(error = %e.message, "a call to a former domain could not be noted");
    }
    res
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn says_who_calls_without_what_they_sent() {
        let none = HeaderMap::new();
        let of = |method: Method, path: &str, headers: &HeaderMap| what(&method, path, headers);
        let post = |path: &str| of(Method::POST, path, &none);
        assert_eq!(post("/api/v1/hooks/17/secret").as_deref(), Some("hooks"));
        assert_eq!(
            post("/api/v1/channels/slack/webhook").as_deref(),
            Some("chat_slack")
        );
        assert_eq!(post("/api/v1/channels/invented/webhook"), None);
        assert_eq!(post("/api/v1/github/webhook").as_deref(), Some("github"));
        assert_eq!(post("/api/v1/auth/refresh").as_deref(), Some("devices"));
        assert_eq!(of(Method::GET, "/api/v1/tasks", &none), None, "a browser");
        let mut device = HeaderMap::new();
        device.insert(header::AUTHORIZATION, "Bearer abc".parse().unwrap());
        assert_eq!(
            of(Method::GET, "/api/v1/tasks", &device).as_deref(),
            Some("devices")
        );
    }

    #[test]
    fn the_same_thing_is_noted_once_in_a_while() {
        let seen = OtherDomains::default();
        assert!(seen.due("old.example.org", "devices"));
        assert!(!seen.due("old.example.org", "devices"));
        assert!(seen.due("old.example.org", "github"));
    }
}
