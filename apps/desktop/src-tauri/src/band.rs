//! The band that stays above everything while Bragnan uses the mouse and the keyboard (ADR-0147): it says so, and its
//! button, or its keys, take them back at once. Nothing is done with them without it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager as _, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, Shortcut};

use crate::desk::held;
use crate::screen::BAND as TITLE;
use crate::{window, work};

pub const BAND: &str = "hands";
/// They take the mouse and the keyboard back, from any program.
const STOPS: &str = "Control+Alt+B";
/// It leaves this long after the last thing that was done.
const STAYS: Duration = Duration::from_secs(60);
const SIZE: (f64, f64) = (460.0, 60.0);

#[derive(Default)]
pub struct Band(Mutex<Option<Uses>>);

#[derive(Clone)]
struct Uses {
    host: String,
    last: Instant,
    /// Whether [`STOPS`] works: another program may have these keys, and on Wayland none may listen to them.
    keys: bool,
}

fn uses(app: &AppHandle) -> &Mutex<Option<Uses>> {
    &app.state::<Band>().inner().0
}

fn listens(app: &AppHandle) -> bool {
    let wayland = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some();
    !wayland && app.global_shortcut().register(STOPS).is_ok()
}

/// Something is about to be done for `host`.
pub fn shows(app: &AppHandle, host: &str) -> tauri::Result<()> {
    let there = {
        let mut uses = held(uses(app));
        if let Some(uses) = uses.as_mut() {
            uses.last = Instant::now();
            host.clone_into(&mut uses.host);
        }
        uses.is_some()
    };
    if there {
        window::tell_page(app, BAND);
        return Ok(());
    }
    // Not under the lock: the main thread answers, and may want it.
    let keys = listens(app);
    *held(uses(app)) = Some(Uses {
        host: host.to_owned(),
        last: Instant::now(),
        keys,
    });
    if let Err(e) = build(app) {
        leaves(app);
        return Err(e);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let left = held(uses(&app))
                .as_ref()
                .map(|u| STAYS.saturating_sub(u.last.elapsed()));
            match left {
                None => return,
                Some(left) if left.is_zero() => return leaves(&app),
                Some(left) => tokio::time::sleep(left).await,
            }
        }
    });
    Ok(())
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    let (width, height) = SIZE;
    let mut builder = WebviewWindowBuilder::new(app, BAND, WebviewUrl::App("hands.html".into()))
        .title(TITLE)
        .inner_size(width, height)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        // What is typed goes to the window that is in front.
        .focused(false)
        .focusable(false)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
    if let Some(screen) = app.primary_monitor()? {
        let at = screen.position().to_logical::<f64>(screen.scale_factor());
        let size = screen.size().to_logical::<f64>(screen.scale_factor());
        builder = builder.position(at.x + (size.width - width) / 2.0, at.y + 8.0);
    }
    builder.build().map(drop)
}

/// It is over, or the person took them back.
pub fn leaves(app: &AppHandle) {
    let Some(uses) = held(uses(app)).take() else {
        return;
    };
    if uses.keys {
        app.global_shortcut().unregister(STOPS).ok();
    }
    if let Some(window) = app.get_webview_window(BAND) {
        window.destroy().ok();
    }
}

/// Whether these are the keys that stop it.
pub fn stops(keys: &Shortcut) -> bool {
    STOPS.parse::<Shortcut>().is_ok_and(|s| s == *keys)
}

/// The keys of the options were taken again, and all the others left with them.
pub fn keys_again(app: &AppHandle) {
    if held(uses(app)).is_some() {
        let keys = listens(app);
        if let Some(uses) = held(uses(app)).as_mut() {
            uses.keys = keys;
        }
    }
}

#[derive(Serialize)]
pub struct Says {
    locale: &'static str,
    texts: &'static serde_json::Value,
    host: String,
    keys: Option<&'static str>,
}

#[tauri::command]
pub fn hands(app: AppHandle) -> Option<Says> {
    let uses = held(uses(&app)).clone()?;
    Some(Says {
        locale: crate::texts::TEXTS.locale,
        texts: &crate::texts::TEXTS.all,
        host: uses.host,
        keys: uses.keys.then_some("Ctrl+Alt+B"),
    })
}

#[tauri::command]
pub fn hands_off(app: AppHandle) {
    work::take_back(&app);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn its_keys_are_known_and_no_choice_of_the_options_takes_them() {
        assert!(stops(&STOPS.parse().unwrap()));
        for other in crate::desk::SHORTCUTS {
            assert!(!stops(&other.parse().unwrap()), "{other}");
        }
    }
}
