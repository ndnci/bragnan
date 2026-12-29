//! The icon by the clock.

use anyhow::{Context as _, Result};
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager as _, Wry};
use tauri_plugin_dialog::{DialogExt as _, MessageDialogButtons};

use crate::desk::{Desk, held};
use crate::texts::{filled, text};
use crate::{here, phrase, shortcut, window, work};

const ID: &str = "bragnan";
const OPEN: &str = "open:";

pub fn build(app: &AppHandle) -> Result<()> {
    TrayIconBuilder::with_id(ID)
        .icon(app.default_window_icon().context("the app has no icon")?.clone())
        .tooltip("Bragnan")
        .menu(&menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "talk" => shortcut::talk(app),
            "pause" => phrase::set(app, false),
            "listen" => phrase::set(app, true),
            "stop" => work::stop(app),
            "start" => work::start_again(app),
            "work" => work::choose(app),
            "settings" | "update" => drop(window::home(app)),
            "quit" => quit(app),
            id => {
                if let Some(id) = id.strip_prefix(OPEN) {
                    open(app, Some(id.to_owned()));
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                open(tray.app_handle(), None);
            }
        })
        .build(app)?;
    Ok(())
}

/// Quits, once the person knows that a Bragnan of this computer stops with the app.
fn quit(app: &AppHandle) {
    if !here::stops_with_app(app) {
        return app.exit(0);
    }
    let here = app.clone();
    app.dialog()
        .message(text("here.quitWhat"))
        .title(text("here.quit"))
        .buttons(MessageDialogButtons::OkCancelCustom(
            text("tray.quit"),
            text("home.cancel"),
        ))
        .show(move |yes| {
            if yes {
                here::stop(&here);
                here.exit(0);
            }
        });
}

/// Opens an instance, the favorite one when none is said, or the app's own window when there is none.
pub fn open(app: &AppHandle, id: Option<String>) {
    let Some(id) = id.or_else(|| app.state::<Desk>().favorite()) else {
        window::home(app).ok();
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if window::open(&app, &id, None).await.is_err() {
            window::trouble(&app, "unreachable");
        }
    });
}

fn menu(app: &AppHandle) -> Result<Menu<Wry>> {
    let desk = app.state::<Desk>();
    let sessions = desk.sessions();
    let mut menu = MenuBuilder::new(app);
    for s in &sessions {
        let name = match sessions.len() {
            1 => text("tray.open"),
            _ => here::name(app, &s.url),
        };
        menu = menu.text(format!("{OPEN}{}", s.instance_id), name);
    }
    if !sessions.is_empty() {
        let unread: i64 = held(&desk.unread).values().sum();
        let count = MenuItemBuilder::new(filled("tray.unread", "count", &unread.to_string()))
            .enabled(false)
            .build(app)?;
        menu = menu.text("talk", text("tray.talk")).item(&count).separator();
    }
    if let Some(on) = phrase::state(app) {
        let (id, name) = match on {
            true => ("pause", "tray.pauseListening"),
            false => ("listen", "tray.listenAgain"),
        };
        menu = menu.text(id, text(name)).separator();
    }
    if let Some(state) = work::state(app) {
        let says = match state.now {
            _ if state.paused => text("tray.paused"),
            Some(kind) => filled("tray.now", "what", &text(&format!("work.did.{kind}"))),
            None => text("tray.ready"),
        };
        let says = MenuItemBuilder::new(says).enabled(false).build(app)?;
        let (id, name) = match state.paused {
            true => ("start", "tray.start"),
            false => ("stop", "tray.stop"),
        };
        menu = menu.item(&says).text(id, text(name));
    }
    if !sessions.is_empty() {
        menu = menu.text("work", text("tray.work")).separator();
    }
    if let Some(says) = here::says(app) {
        let says = MenuItemBuilder::new(text(says)).enabled(false).build(app)?;
        menu = menu.item(&says).separator();
    }
    if let Some(version) = held(&desk.newer).as_deref() {
        menu = menu.text("update", filled("tray.update", "version", version));
    }
    Ok(menu
        .text("settings", text("tray.settings"))
        .text("quit", text("tray.quit"))
        .build()?)
}

/// After a change of the instances or of what is unread.
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(ID) else { return };
    if let Ok(menu) = menu(app) {
        tray.set_menu(Some(menu)).ok();
    }
}
