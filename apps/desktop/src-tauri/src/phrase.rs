//! The phrase that wakes Bragnan (ADR-0146), in the app. The page of the instance listens, as in a browser: its window
//! goes on when it is closed, because it is only hidden. The page can say five words to the app and nothing else, with
//! a secret that the frames inside it do not have (ADR-0143).

use std::time::Duration;

use tauri::{AppHandle, Manager as _, Url};

use crate::desk::{Desk, held};
use crate::{tray, window};

/// The network may come after the app when a computer starts. Then the person opens the window themselves.
const TRIES: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_secs(10),
    Duration::from_secs(60),
    Duration::from_secs(300),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    /// The phrase was heard: the window comes to the front.
    Heard,
    /// It asks for the microphone.
    Opens,
    Listens,
    Paused,
    /// The person does not want this computer to listen, or not any more.
    Off,
}

/// What the page finds, to say it with. Only in the page itself, not in its frames.
pub fn script(secret: &str) -> String {
    format!(
        "if (window === window.top) Object.defineProperty(window, 'bragnanApp', {{ value: {} }})",
        serde_json::Value::from(secret)
    )
}

/// Reads `bragnan://window/<word>?s=<secret>`.
pub fn read(to: &Url, secret: &str) -> Option<Said> {
    let ours = to.scheme() == "bragnan"
        && to.host_str() == Some("window")
        && to.query_pairs().eq([("s".into(), secret.into())]);
    match to.path() {
        _ if !ours => None,
        "/heard" => Some(Said::Heard),
        "/opens" => Some(Said::Opens),
        "/listens" => Some(Said::Listens),
        "/paused" => Some(Said::Paused),
        "/off" => Some(Said::Off),
        _ => None,
    }
}

pub fn said(app: &AppHandle, id: &str, said: Said) {
    // Not inside the navigation that said it: the window is about to be shown.
    let (app, id) = (app.clone(), id.to_owned());
    tauri::async_runtime::spawn(async move {
        let desk = app.state::<Desk>();
        if said == Said::Heard {
            if held(&desk.listening).get(&id) == Some(&true) {
                window::front(&app, &id);
            }
            return;
        }
        if let Some(window) = window::of_instance(&app, &id) {
            window::aside(&window, said == Said::Opens);
        }
        let on = matches!(said, Said::Opens | Said::Listens);
        let state = match said {
            Said::Off => held(&desk.listening).remove(&id).map(|_| false),
            _ => held(&desk.listening).insert(id.clone(), on),
        };
        let wanted = said != Said::Off;
        if desk.options().listens.contains(&id) != wanted {
            desk.change(|o| {
                if wanted {
                    o.listens.insert(id.clone());
                } else {
                    o.listens.remove(&id);
                }
            })
            .ok();
        }
        if state != Some(on) || !wanted {
            tray::refresh(&app);
        }
    });
}

/// Whether some window listens, or was paused by the person; `None` when nobody asked for it.
pub fn state(app: &AppHandle) -> Option<bool> {
    let desk = app.state::<Desk>();
    let listening = held(&desk.listening);
    (!listening.is_empty()).then(|| listening.values().any(|on| *on))
}

/// From the icon by the clock.
pub fn set(app: &AppHandle, on: bool) {
    let ids: Vec<String> = held(&app.state::<Desk>().listening).keys().cloned().collect();
    for window in ids.iter().filter_map(|id| window::of_instance(app, id)) {
        window::tell(&window, &serde_json::json!({ "listen": on }));
    }
}

/// Opens the window of an instance without showing it, for its page to listen.
pub fn waits(app: &AppHandle, id: &str) {
    let (app, id) = (app.clone(), id.to_owned());
    tauri::async_runtime::spawn(async move {
        for wait in TRIES {
            tokio::time::sleep(wait).await;
            if window::of_instance(&app, &id).is_some() || window::hidden(&app, &id).await.is_ok() {
                return;
            }
        }
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_page_says_five_words_and_only_with_its_secret() {
        let read = |url: &str| read(&url.parse().unwrap(), "abc");
        assert_eq!(read("bragnan://window/heard?s=abc"), Some(Said::Heard));
        assert_eq!(read("bragnan://window/opens?s=abc"), Some(Said::Opens));
        assert_eq!(read("bragnan://window/listens?s=abc"), Some(Said::Listens));
        assert_eq!(read("bragnan://window/paused?s=abc"), Some(Said::Paused));
        assert_eq!(read("bragnan://window/off?s=abc"), Some(Said::Off));
        for other in [
            "bragnan://window/heard",
            "bragnan://window/heard?s=abd",
            "bragnan://window/heard?s=abc&s=abc",
            "bragnan://window/open?s=abc",
            "bragnan://pair/heard?s=abc",
            "https://window/heard?s=abc",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    #[test]
    fn a_frame_is_not_given_the_secret() {
        let script = script("a'b\"c");
        assert!(script.starts_with("if (window === window.top)"));
        assert!(script.contains(r#"{ value: "a'b\"c" }"#), "{script}");
    }
}
