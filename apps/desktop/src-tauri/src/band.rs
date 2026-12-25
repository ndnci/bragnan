//! The band that stays above everything while Bragnan uses the mouse and the keyboard (ADR-0147): it says so, and its
//! button, or its keys, take them back at once. Nothing is done with them without it.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bragnan_computer::answer::Failed;
use serde::Serialize;
use tauri::{AppHandle, LogicalPosition, Manager as _, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, Shortcut};

use crate::desk::held;
use crate::screen::BAND as TITLE;
use crate::{window, work};

pub const BAND: &str = "hands";
/// They take the mouse and the keyboard back, from any program.
const STOPS: &str = "Control+Alt+B";
/// It leaves this long after the last thing that was done.
const STAYS: Duration = Duration::from_secs(60);
const SIZE: (f64, f64) = (580.0, 60.0);
/// Its page takes less than this to show its button.
const DRAWS: Duration = Duration::from_secs(8);

#[derive(Default)]
pub struct Band(Mutex<Option<Uses>>);

#[derive(Clone)]
struct Uses {
    /// The instance that uses them now.
    id: String,
    host: String,
    last: Instant,
    /// Whether [`STOPS`] works: another program may have these keys, and on Wayland none may listen to them.
    keys: bool,
    /// Whether its page showed what it says and its button.
    drawn: bool,
}

fn uses(app: &AppHandle) -> &Mutex<Option<Uses>> {
    &app.state::<Band>().inner().0
}

fn listens(app: &AppHandle) -> bool {
    let wayland = cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some();
    !wayland && app.global_shortcut().register(STOPS).is_ok()
}

/// Something is about to be done for an instance, on the screen that has this place.
pub fn shows(app: &AppHandle, id: &str, host: &str, at: (i32, i32)) -> tauri::Result<()> {
    let there = {
        let mut uses = held(uses(app));
        if let Some(uses) = uses.as_mut() {
            uses.last = Instant::now();
            id.clone_into(&mut uses.id);
            host.clone_into(&mut uses.host);
        }
        uses.is_some()
    };
    if there {
        // Something else may have closed it, or it is on another screen than the one that is worked on.
        match app.get_webview_window(BAND) {
            Some(window) => {
                if let Some(place) = place(app, at)? {
                    window.set_position(place)?;
                }
                window.show()?;
                window::tell_page(app, BAND);
            }
            None => {
                if let Some(uses) = held(uses(app)).as_mut() {
                    uses.drawn = false;
                }
                build(app, at)?;
            }
        }
        return Ok(());
    }
    // Not under the lock: the main thread answers, and may want it.
    let keys = listens(app);
    *held(uses(app)) = Some(Uses {
        id: id.to_owned(),
        host: host.to_owned(),
        last: Instant::now(),
        keys,
        drawn: false,
    });
    if let Err(e) = build(app, at) {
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

/// At the top of the screen that has this place, in its middle.
fn place(app: &AppHandle, (x, y): (i32, i32)) -> tauri::Result<Option<LogicalPosition<f64>>> {
    let screen = match app.monitor_from_point(x.into(), y.into())? {
        None => app.primary_monitor()?,
        there => there,
    };
    Ok(screen.map(|screen| {
        let at = screen.position().to_logical::<f64>(screen.scale_factor());
        let size = screen.size().to_logical::<f64>(screen.scale_factor());
        LogicalPosition::new(at.x + (size.width - SIZE.0) / 2.0, at.y + 8.0)
    }))
}

/// Waits until the person can see it and its button: nothing is done with their mouse otherwise.
pub async fn there(app: &AppHandle) -> Result<(), Failed> {
    let since = Instant::now();
    loop {
        // They took the mouse back meanwhile.
        let drawn = held(uses(app)).as_ref().ok_or(Failed::Stopped)?.drawn;
        let seen = app
            .get_webview_window(BAND)
            .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true));
        if drawn && seen {
            return Ok(());
        }
        if since.elapsed() > DRAWS {
            return Err(Failed::System {
                said: "the band that says it could not be shown".into(),
            });
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn build(app: &AppHandle, at: (i32, i32)) -> tauri::Result<()> {
    let (width, height) = SIZE;
    let mut builder = WebviewWindowBuilder::new(app, BAND, WebviewUrl::App("hands.html".into()))
        .title(TITLE)
        .inner_size(width, height)
        .decorations(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        // What is typed goes to the window that is in front.
        .focused(false)
        .focusable(false)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny);
    // GTK gives a window that cannot be resized the height it likes, which is not this one.
    builder = if cfg!(target_os = "linux") {
        builder
            .min_inner_size(width, height)
            .max_inner_size(width, height)
    } else {
        builder.resizable(false)
    };
    if let Some(at) = place(app, at)? {
        builder = builder.position(at.x, at.y);
    }
    builder.build().map(drop)
}

/// What this instance did is over; another one may be using them.
pub fn leaves_for(app: &AppHandle, id: &str) {
    if held(uses(app)).as_ref().is_some_and(|u| u.id == id) {
        leaves(app);
    }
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

/// The page shows it.
#[tauri::command]
pub fn hands_shown(app: AppHandle) {
    if let Some(uses) = held(uses(&app)).as_mut() {
        uses.drawn = true;
    }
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
