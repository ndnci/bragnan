//! The notifications of the system, and what is new on each instance.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bragnan_paired::http::{Client, part};
use serde::Deserialize;
use tauri::{AppHandle, Manager as _};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::desk::{Desk, held};
use crate::texts::{filled, text};
use crate::window;

/// Between two questions to an instance.
const PAUSE: Duration = Duration::from_secs(30);
/// Shown one by one; the others are counted in one.
const ONE_BY_ONE: usize = 3;
/// Notifications whose click is waited for, each by a thread. Beyond, they are shown all the same.
const WAITED_FOR: usize = 12;
static WAITING: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Deserialize)]
struct News {
    version: String,
    unread: i64,
    #[serde(with = "time::serde::rfc3339")]
    next: OffsetDateTime,
    items: Vec<Item>,
}

#[derive(Debug, Deserialize)]
struct Item {
    id: String,
    title: String,
    body: Option<String>,
    path: String,
}

/// Shows a notification. A click on it opens `at`: an instance and a path on it.
pub fn show(app: &AppHandle, at: Option<(String, String)>, title: &str, body: &str) {
    let mut note = notify_rust::Notification::new();
    note.appname("Bragnan").summary(title);
    // The system reads some marks in the text of a notification: what comes from outside has none.
    note.body(&if cfg!(target_os = "linux") {
        plain(body)
    } else {
        body.to_owned()
    });
    #[cfg(target_os = "linux")]
    note.icon("bragnan-desktop")
        .hint(notify_rust::Hint::DesktopEntry("Bragnan".to_owned()));
    #[cfg(target_os = "windows")]
    note.app_id(&app.config().identifier);
    if at.is_some() {
        note.action("default", &text("home.open"));
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let Ok(shown) = note.show() else { return };
        let Some((id, path)) = at else { return };
        if WAITING.fetch_add(1, Ordering::Relaxed) < WAITED_FOR {
            shown.wait_for_action(|action| {
                if action == "default" {
                    tauri::async_runtime::spawn(async move {
                        if window::open(&app, &id, Some(&path)).await.is_err() {
                            window::trouble(&app, "unreachable");
                        }
                    });
                }
            });
        }
        WAITING.fetch_sub(1, Ordering::Relaxed);
    });
}

/// Whether `theirs` is a later version than `ours`: the first three numbers count.
fn newer(theirs: &str, ours: &str) -> bool {
    let read = |version: &str| {
        let numbers: Vec<u64> = version
            .split(['.', '-', '+'])
            .take(3)
            .filter_map(|n| n.parse().ok())
            .collect();
        (numbers.len() == 3).then_some(numbers)
    };
    matches!((read(theirs), read(ours)), (Some(theirs), Some(ours)) if theirs > ours)
}

fn plain(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Said once in the life of the app: closing the window did not stop it.
pub fn stays(app: &AppHandle) {
    let desk = app.state::<Desk>();
    if !desk.options().said_it_stays && desk.change(|o| o.said_it_stays = true).is_ok() {
        show(app, None, &text("notes.stays"), &text("notes.staysBody"));
    }
}

pub fn signed_out(app: &AppHandle, host: &str) {
    show(
        app,
        None,
        &text("notes.signedOut"),
        &filled("notes.signedOutBody", "host", host),
    );
}

/// Follows an instance while this computer is connected to it.
pub fn watch(app: &AppHandle, id: &str) {
    if !held(&app.state::<Desk>().watched).insert(id.to_owned()) {
        return;
    }
    let (app, id) = (app.clone(), id.to_owned());
    tauri::async_runtime::spawn(async move {
        let mut after = OffsetDateTime::now_utc();
        let mut shown = HashSet::new();
        // One light question every half minute, with nothing started and nothing left behind: it needs no end
        // (ADR-0127), and a server that does not answer now may answer later.
        loop {
            match ask(&app, &id, after).await {
                Asked::News(news) => tell(&app, &id, news, &mut after, &mut shown),
                Asked::Nothing => {}
                Asked::Gone => {
                    window::signed_out(&app, &id);
                    break;
                }
                Asked::Forgotten => break,
            }
            tokio::time::sleep(PAUSE).await;
        }
        held(&app.state::<Desk>().watched).remove(&id);
    });
}

enum Asked {
    News(News),
    Nothing,
    /// The instance closed the session.
    Gone,
    /// The person disconnected this computer.
    Forgotten,
}

async fn ask(app: &AppHandle, id: &str, after: OffsetDateTime) -> Asked {
    let desk = app.state::<Desk>();
    let Ok(mut client) = desk.store(id).and_then(Client::open) else {
        return Asked::Forgotten;
    };
    let from = after.format(&Rfc3339).unwrap_or_default();
    let answer = client
        .get(&format!("/api/v1/notifications/computer?after={}", part(&from)))
        .await;
    match answer.map(serde_json::from_value::<News>) {
        Ok(Ok(news)) => Asked::News(news),
        // Disconnected while it was asked.
        _ if desk.store(id).and_then(|s| s.load()).is_err() => Asked::Forgotten,
        _ if client.gone() => Asked::Gone,
        _ => Asked::Nothing,
    }
}

fn tell(app: &AppHandle, id: &str, news: News, after: &mut OffsetDateTime, shown: &mut HashSet<String>) {
    let desk = app.state::<Desk>();
    if newer(&news.version, env!("CARGO_PKG_VERSION"))
        && held(&desk.newer).replace(news.version.clone()).is_none()
    {
        window::changed(app);
        crate::tray::refresh(app);
    }
    if held(&desk.unread).insert(id.to_owned(), news.unread) != Some(news.unread) {
        crate::tray::refresh(app);
    }
    if news.next > *after {
        // What was shown before is not given again, unless quiet hours hold something older.
        shown.retain(|seen| news.items.iter().any(|i| i.id == *seen));
        *after = news.next;
    }
    let new: Vec<Item> = news
        .items
        .into_iter()
        .filter(|i| shown.insert(i.id.clone()))
        .collect();
    // In front of the person already: the page shows it.
    let in_front = window::of_instance(app, id).is_some_and(|w| w.is_focused().unwrap_or(false));
    if !desk.options().notifications || in_front {
        return;
    }
    for item in new.iter().take(ONE_BY_ONE) {
        show(
            app,
            Some((id.to_owned(), item.path.clone())),
            &item.title,
            item.body.as_deref().unwrap_or_default(),
        );
    }
    if new.len() > ONE_BY_ONE {
        let others = filled("notes.more", "count", &(new.len() - ONE_BY_ONE).to_string());
        show(app, Some((id.to_owned(), "/inbox".to_owned())), &others, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_later_version_is_seen() {
        for (theirs, later) in [
            ("0.10.0", true),
            ("0.9.2", true),
            ("0.9.1", false),
            ("0.8.12", false),
            ("", false),
            ("<b>9</b>", false),
        ] {
            assert_eq!(newer(theirs, "0.9.1"), later, "{theirs}");
        }
    }

    #[test]
    fn what_comes_from_outside_has_no_marks() {
        assert_eq!(
            plain("<a href=\"https://evil.example\">Tom & Ada</a>"),
            "&lt;a href=\"https://evil.example\"&gt;Tom &amp; Ada&lt;/a&gt;"
        );
    }
}
