//! Events from GitHub (ADR-0078). The app is found by the delivery's target id, the body checked
//! against `X-Hub-Signature-256` with the app's secret in constant time, and a delivery handled
//! once. An event reaches only the people who linked that installation and whose last listing
//! holds the repository; it becomes an automation event in their own space and, when it concerns
//! them, a notification. What GitHub sends (titles, texts, names) stays data.

use aws_lc_rs::hmac;
use bragnan_core::error::Error;
use bragnan_db::db_err;
use bragnan_notify::{New, Priority, notify_system, text};
use bragnan_vault::Envelope;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{Settings, app};

/// Largest body accepted (GitHub caps deliveries at 25 MB; the events used here are far smaller).
pub const MAX_BODY: usize = 2 * 1024 * 1024;

/// The delivery's headers.
pub struct Delivery<'a> {
    pub event: &'a str,
    pub id: &'a str,
    pub signature: Option<&'a str>,
    /// `X-GitHub-Hook-Installation-Target-ID`: the app's id.
    pub target_id: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Handled: how many people it reached.
    Accepted(usize),
    /// Already handled.
    Duplicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejected {
    /// No app here has that id, or it takes no events.
    UnknownApp,
    BadSignature,
    TooLarge,
    Malformed,
}

/// `sha256=<hex>` of the body with the secret, compared in constant time.
pub fn signed(secret: &str, body: &[u8], header: Option<&str>) -> bool {
    let Some(hex) = header.and_then(|h| h.strip_prefix("sha256=")) else {
        return false;
    };
    let Some(given) = decode_hex(hex) else {
        return false;
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, body, &given).is_ok()
}

fn decode_hex(s: &str) -> Option<Vec<u8>> {
    if s.len() != 64 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn text_of(v: &Value, max: usize) -> String {
    v.as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

/// A GitHub address of this event, kept only when it is on GitHub itself.
fn github_url(settings: &Settings, v: &Value) -> Option<String> {
    v.as_str()
        .filter(|u| u.starts_with(&format!("{}/", settings.web_url)) && u.len() <= 400)
        .map(str::to_owned)
}

/// `@login` in a text, as a whole word.
fn mentions(body: &str, login: &str) -> bool {
    let needle = format!("@{}", login.to_lowercase());
    let hay = body.to_lowercase();
    hay.match_indices(&needle).any(|(i, _)| {
        let before = hay[..i].chars().next_back();
        let after = hay[i + needle.len()..].chars().next();
        before.is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '/'))
            && after.is_none_or(|c| !(c.is_alphanumeric() || c == '-'))
    })
}

/// What an event says, for automations and notifications.
struct Event {
    kind: &'static str,
    action: String,
    repository: String,
    repository_id: i64,
    number: Option<i64>,
    title: String,
    url: Option<String>,
    git_ref: Option<String>,
    sender: String,
    /// The text that may mention someone (an issue, a pull request or a comment).
    body: String,
    assignee: Option<String>,
    reviewer: Option<String>,
}

fn event(settings: &Settings, name: &str, p: &Value) -> Option<Event> {
    let kind = match name {
        "push" => "github.push",
        "pull_request" => "github.pull_request",
        "issues" => "github.issue",
        "issue_comment" => "github.comment",
        _ => return None,
    };
    let repository = text_of(&p["repository"]["full_name"], 140);
    let repository_id = p["repository"]["id"].as_i64()?;
    if !crate::valid_repository(&repository) {
        return None;
    }
    let item = match name {
        "pull_request" => &p["pull_request"],
        "issues" | "issue_comment" => &p["issue"],
        _ => &Value::Null,
    };
    let (title, url, body) = match name {
        "push" => (
            text_of(&p["head_commit"]["message"], 200),
            github_url(settings, &p["compare"]),
            String::new(),
        ),
        "issue_comment" => (
            text_of(&item["title"], 200),
            github_url(settings, &p["comment"]["html_url"]),
            text_of(&p["comment"]["body"], 20_000),
        ),
        _ => (
            text_of(&item["title"], 200),
            github_url(settings, &item["html_url"]),
            text_of(&item["body"], 20_000),
        ),
    };
    Some(Event {
        kind,
        action: text_of(&p["action"], 40),
        repository,
        repository_id,
        number: item["number"].as_i64(),
        title,
        url,
        git_ref: p["ref"].as_str().map(|r| r.chars().take(200).collect()),
        sender: text_of(&p["sender"]["login"], 39),
        body,
        assignee: p["assignee"]["login"].as_str().map(str::to_owned),
        reviewer: p["requested_reviewer"]["login"].as_str().map(str::to_owned),
    })
}

/// Handles one delivery (system path: no person is signed in).
pub async fn receive(
    pool: &PgPool,
    env: &Envelope,
    settings: &Settings,
    d: &Delivery<'_>,
    body: &[u8],
) -> Result<Result<Outcome, Rejected>, Error> {
    if body.len() > MAX_BODY {
        return Ok(Err(Rejected::TooLarge));
    }
    let Some(app_id) = d.target_id.and_then(|t| t.trim().parse::<i64>().ok()) else {
        return Ok(Err(Rejected::UnknownApp));
    };
    let Some(app) = app::load_by_app_id(pool, env, app_id).await? else {
        return Ok(Err(Rejected::UnknownApp));
    };
    let Some(secret) = app.secrets.webhook_secret.as_deref() else {
        return Ok(Err(Rejected::UnknownApp));
    };
    if !signed(secret, body, d.signature) {
        return Ok(Err(Rejected::BadSignature));
    }
    if d.id.is_empty() || d.id.len() > 100 {
        return Ok(Err(Rejected::Malformed));
    }
    let fresh = sqlx::query(
        "INSERT INTO github_deliveries (delivery_id) VALUES ($1) ON CONFLICT (delivery_id) DO NOTHING",
    )
    .bind(d.id)
    .execute(pool)
    .await
    .map_err(db_err)?
    .rows_affected()
        == 1;
    sqlx::query("DELETE FROM github_deliveries WHERE received_at < now() - interval '3 days'")
        .execute(pool)
        .await
        .map_err(db_err)?;
    if !fresh {
        return Ok(Ok(Outcome::Duplicate));
    }
    let Ok(payload) = serde_json::from_slice::<Value>(body) else {
        return Ok(Err(Rejected::Malformed));
    };
    let installation = payload["installation"]["id"].as_i64();
    let reached = match (d.event, installation) {
        ("installation", Some(id)) => installation_changed(pool, app.tenant_id, id, &payload).await?,
        ("installation_repositories", Some(id)) => {
            // The repositories changed: each person's list is read again at their next visit.
            sqlx::query(
                "UPDATE github_installations SET synced_at = to_timestamp(0) WHERE tenant_id = $1 AND installation_id = $2",
            )
            .bind(app.tenant_id)
            .bind(id)
            .execute(pool)
            .await
            .map_err(db_err)?;
            sqlx::query(
                "UPDATE github_accounts SET synced_at = NULL WHERE id IN
                   (SELECT account_id FROM github_installations WHERE tenant_id = $1 AND installation_id = $2)",
            )
            .bind(app.tenant_id)
            .bind(id)
            .execute(pool)
            .await
            .map_err(db_err)?;
            0
        }
        (name, Some(id)) => match event(settings, name, &payload) {
            Some(e) => dispatch(pool, app.tenant_id, id, &e).await?,
            None => 0,
        },
        _ => 0,
    };
    Ok(Ok(Outcome::Accepted(reached)))
}

/// Removed or suspended on GitHub: the people who had it are told, once.
async fn installation_changed(pool: &PgPool, tenant: Uuid, id: i64, p: &Value) -> Result<usize, Error> {
    let action = p["action"].as_str().unwrap_or_default();
    let people: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT gi.user_id, gi.account_login, u.locale FROM github_installations gi JOIN users u ON u.id = gi.user_id
         WHERE gi.tenant_id = $1 AND gi.installation_id = $2",
    )
    .bind(tenant)
    .bind(id)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    match action {
        "deleted" => {
            sqlx::query("DELETE FROM github_installations WHERE tenant_id = $1 AND installation_id = $2")
                .bind(tenant)
                .bind(id)
                .execute(pool)
                .await
                .map_err(db_err)?;
        }
        "suspend" | "unsuspend" => {
            sqlx::query("UPDATE github_installations SET suspended = $3 WHERE tenant_id = $1 AND installation_id = $2")
                .bind(tenant)
                .bind(id)
                .bind(action == "suspend")
                .execute(pool)
                .await
                .map_err(db_err)?;
        }
        _ => return Ok(0),
    }
    if action == "unsuspend" {
        return Ok(people.len());
    }
    for (user, account, locale) in &people {
        let t = text::texts(locale);
        notify_system(
            pool,
            New {
                user_id: *user,
                kind: "github.installation_removed",
                title: text::fill(t.github_removed_title, &[("account", account)]),
                body: Some(t.github_removed_body.to_owned()),
                subject: json!({ "kind": "settings", "id": "github" }),
                priority: Priority::Normal,
                group_key: None,
                dedup_key: Some(format!("github.installation:{id}:{action}")),
            },
        )
        .await?;
    }
    Ok(people.len())
}

/// An event in a repository: to the people who can see it.
async fn dispatch(pool: &PgPool, tenant: Uuid, installation: i64, e: &Event) -> Result<usize, Error> {
    let people: Vec<(Uuid, String, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT gi.user_id, ga.login, u.locale,
                (SELECT w.id FROM workspaces w WHERE w.kind = 'personal' AND w.created_by = gi.user_id)
         FROM github_installations gi
         JOIN github_accounts ga ON ga.id = gi.account_id
         JOIN users u ON u.id = gi.user_id
         WHERE gi.tenant_id = $1 AND gi.installation_id = $2 AND $3 = ANY (gi.repository_ids)
           AND NOT gi.suspended AND ga.status = 'active' AND u.disabled_at IS NULL",
    )
    .bind(tenant)
    .bind(installation)
    .bind(e.repository_id)
    .fetch_all(pool)
    .await
    .map_err(db_err)?;
    let subject = json!({
        "kind": "github",
        "event": e.kind,
        "repository": e.repository,
        "action": e.action,
        "number": e.number,
        "title": e.title,
        "url": e.url,
        "ref": e.git_ref,
        "sender": e.sender,
    });
    for (user, login, locale, workspace) in &people {
        // A person's own actions never start their automations: no loops through GitHub.
        let own = e.sender.eq_ignore_ascii_case(login);
        if let Some(ws) = workspace
            && !own
        {
            sqlx::query(
                "INSERT INTO app_events (id, tenant_id, workspace_id, kind, subject) VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(Uuid::now_v7())
            .bind(tenant)
            .bind(ws)
            .bind(e.kind)
            .bind(&subject)
            .execute(pool)
            .await
            .map_err(db_err)?;
        }
        if own {
            continue;
        }
        let t = text::texts(locale);
        let is = |who: &Option<String>| who.as_deref().is_some_and(|w| w.eq_ignore_ascii_case(login));
        let (kind, template) = match (e.kind, e.action.as_str()) {
            ("github.pull_request", "review_requested") if is(&e.reviewer) => {
                ("github.review_requested", t.github_review_title)
            }
            ("github.pull_request" | "github.issue", "assigned") if is(&e.assignee) => {
                ("github.assigned", t.github_assigned_title)
            }
            ("github.pull_request" | "github.issue", "opened") | ("github.comment", "created")
                if mentions(&e.body, login) =>
            {
                ("github.mentioned", t.github_mentioned_title)
            }
            _ => continue,
        };
        notify_system(
            pool,
            New {
                user_id: *user,
                kind,
                title: text::fill(template, &[("repository", &e.repository)]),
                body: (!e.title.is_empty()).then(|| e.title.clone()),
                subject: json!({ "kind": "github", "url": e.url }),
                priority: Priority::Normal,
                group_key: Some(format!("github:{}", e.repository)),
                dedup_key: None,
            },
        )
        .await?;
    }
    Ok(people.len())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn signatures_match_the_example_of_github() {
        // docs.github.com, "Validating webhook deliveries", test values.
        let secret = "It's a Secret to Everybody";
        let good = "sha256=757107ea0eb2509fc211221cce984b8a37570b6d7586c22c46f4379c8b043e17";
        assert!(signed(secret, b"Hello, World!", Some(good)));
        assert!(!signed(secret, b"Hello, World?", Some(good)));
        assert!(!signed("another", b"Hello, World!", Some(good)));
        assert!(!signed(secret, b"Hello, World!", None));
        assert!(!signed(secret, b"Hello, World!", Some(&good[7..])));
        assert!(!signed(secret, b"Hello, World!", Some("sha256=zz")));
    }

    #[test]
    fn mentions_are_whole_logins() {
        assert!(mentions("cc @Octo-Cat please", "octo-cat"));
        assert!(mentions("@octo", "octo"));
        assert!(!mentions("@octocat", "octo"));
        assert!(!mentions("mail me at x@octo.org", "octo"));
        assert!(!mentions("see team/@octo", "octo"));
    }

    #[test]
    fn events_keep_only_what_is_needed_and_github_links() {
        let s = Settings {
            web_url: "https://github.com".into(),
            api_url: "https://api.github.com".into(),
            public_url: "https://b.example.org".into(),
            private_origins: Arc::new(Vec::new()),
        };
        let p = json!({
            "action": "opened",
            "repository": { "id": 9, "full_name": "octo/hello" },
            "issue": { "number": 3, "title": "Crash\u{0007} on start", "html_url": "https://evil.example/x", "body": "hi @ada" },
            "sender": { "login": "bob" },
        });
        let e = event(&s, "issues", &p).unwrap();
        assert_eq!(e.kind, "github.issue");
        assert_eq!(e.title, "Crash on start");
        assert_eq!(e.url, None, "only links to GitHub itself");
        assert_eq!(e.number, Some(3));
        assert!(mentions(&e.body, "ada"));
        assert!(event(&s, "star", &p).is_none());
        let bad = json!({ "repository": { "id": 9, "full_name": "../x" } });
        assert!(event(&s, "push", &bad).is_none());
    }
}
