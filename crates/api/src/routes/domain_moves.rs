//! What an instance has that knows its main address (ADR-0265): what to change elsewhere when another domain becomes
//! the main one, what Bragnan changes by itself, and what still calls the former one.

use bragnan_channels::{ALL, webhook_path};
use bragnan_core::Error;
use bragnan_domains::moves::{self, Called};
use serde::Serialize;
use time::OffsetDateTime;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::state::AppState;

/// The domain that was the main one until lately.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = FormerMainDomain)]
pub struct FormerMain {
    pub id: Uuid,
    pub domain: String,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub until: OffsetDateTime,
}

/// Who changes the address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = DomainChangeBy)]
pub enum By {
    /// Bragnan does it, or the device that follows it.
    Itself,
    /// Whoever runs the instance, at the service.
    Administrator,
    /// Each person, for what is theirs.
    People,
}

/// Something that knows the main address of the instance.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[schema(as = DomainToChange)]
pub struct ToChange {
    /// `google`, `oidc`, `chat_slack`, `github_sign_in`, `hooks`, `passkeys`, `devices`… The apps say it in words.
    pub what: String,
    /// The addresses to give, after the domain. Empty when there is nothing to copy.
    pub paths: Vec<String>,
    pub by: By,
    /// How many there are, when they are several people's.
    pub count: Option<i64>,
    /// Where it is changed, when it has a page of its own.
    pub page: Option<String>,
    /// It called another domain than the main one, the last time then.
    #[serde(with = "time::serde::rfc3339::option")]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub called_at: Option<OffsetDateTime>,
    /// The domain it called.
    pub called: Option<String>,
}

/// Chat apps that the worker tells where to call when it starts (`set_webhook`).
const GIVEN_BY_BRAGNAN: [&str; 3] = ["telegram", "viber", "zalo"];

fn one(what: impl Into<String>, by: By, paths: &[&str]) -> ToChange {
    ToChange {
        what: what.into(),
        paths: paths.iter().map(|p| (*p).to_owned()).collect(),
        by,
        count: None,
        page: None,
        called_at: None,
        called: None,
    }
}

pub(super) async fn to_change(
    state: &AppState,
    github: Option<bragnan_github::app::AppInfo>,
    called: &[Called],
) -> Result<Vec<ToChange>, Error> {
    let cfg = &state.cfg;
    let n = moves::counted(state.db.system(), &state.github.hook_url()).await?;
    let mut all = Vec::new();
    // First what keeps people out, then what stops arriving, then what follows by itself.
    let many = |what: &str, by: By, count: i64, paths: &[&str]| {
        (count > 0).then(|| ToChange {
            count: Some(count),
            ..one(what, by, paths)
        })
    };
    all.extend(many("passkeys_alone", By::People, n.passkeys_alone, &[]));
    all.extend(many("passkeys", By::People, n.passkeys - n.passkeys_alone, &[]));
    if cfg.oidc.is_some() {
        all.push(one("oidc", By::Administrator, &["/api/v1/auth/oidc/callback"]));
    }
    if cfg.saml.is_some() {
        use bragnan_identity::saml::{ANSWER_PATH, METADATA_PATH};
        all.push(one("saml", By::Administrator, &[METADATA_PATH, ANSWER_PATH]));
    }
    if n.directory {
        all.push(one("scim", By::Administrator, &[super::scim::PATH]));
    }
    for (what, set) in [
        ("google", cfg.oauth_google.is_some()),
        ("microsoft", cfg.oauth_microsoft.is_some()),
        ("dropbox", cfg.oauth_dropbox.is_some()),
    ] {
        if set {
            all.push(one(what, By::Administrator, &[bragnan_oauth::CALLBACK_PATH]));
        }
    }
    if let Some(app) = github {
        use bragnan_github::{CALLBACK_PATH, SETUP_PATH, WEBHOOK_PATH};
        all.push(ToChange {
            page: Some(app.html_url.clone()),
            ..one("github_sign_in", By::Administrator, &[CALLBACK_PATH, SETUP_PATH])
        });
        if let Some(late) = n.github_late {
            // Bragnan gives GitHub the address; when it could not, somebody does.
            let (by, paths): (By, &[&str]) = match late {
                true => (By::Administrator, &[WEBHOOK_PATH]),
                false => (By::Itself, &[]),
            };
            all.push(one("github", by, paths));
        }
    }
    for about in ALL.iter().map(|c| c.about()) {
        let Some(app) = bragnan_channels::Channel::parse(about.id).and_then(|c| state.chats.get(c)) else {
            continue;
        };
        let what = format!("chat_{}", about.id);
        if about.callback {
            all.push(one(what, By::Administrator, &[&webhook_path(about.id)]));
        } else if !app.polls() && GIVEN_BY_BRAGNAN.contains(&about.id) {
            all.push(one(what, By::Itself, &[]));
        }
    }
    if state.addresses.relaynest.is_some() {
        all.push(one(
            "mail",
            By::Administrator,
            &["/api/v1/relaynest/api/webhooks"],
        ));
    }
    all.extend(many("hooks", By::People, n.hooks, &[]));
    all.extend(many("banks", By::People, n.banks, &["/api/v1/bank/back"]));
    all.extend(many("programs", By::People, n.tokens, &["/api/v1"]));
    all.extend(many("devices", By::Itself, n.devices, &[]));
    for c in called {
        match all.iter_mut().find(|t| t.what == c.what) {
            // The latest comes first.
            Some(t) if t.called_at.is_none() => {
                t.called_at = Some(c.last_at);
                t.called = Some(c.domain.clone());
            }
            Some(_) => {}
            // It was removed here, and still calls.
            None => all.push(ToChange {
                called_at: Some(c.last_at),
                called: Some(c.domain.clone()),
                ..one(c.what.clone(), By::Administrator, &[])
            }),
        }
    }
    Ok(all)
}
