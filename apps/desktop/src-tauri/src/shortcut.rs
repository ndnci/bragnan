//! The keys that bring Bragnan from any program. On Wayland no program may listen to the keyboard: the
//! system does it, asks the person, and its settings change the keys.

use tauri::{AppHandle, Manager as _};
use tauri_plugin_global_shortcut::GlobalShortcutExt as _;

use crate::desk::{Desk, SHORTCUTS, ShortcutState, held};
use crate::{band, window};

/// Takes the keys of the options, or leaves them.
pub fn apply(app: &AppHandle) {
    let desk = app.state::<Desk>();
    let keys = desk.options().shortcut;
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        portal::apply(app, keys);
        return;
    }
    let keyboard = app.global_shortcut();
    keyboard.unregister_all().ok();
    let state = match keys.as_deref().filter(|k| SHORTCUTS.contains(k)) {
        None => ShortcutState::Off,
        Some(keys) => match keyboard.register(keys) {
            Ok(()) => ShortcutState::Works,
            Err(_) => ShortcutState::Taken,
        },
    };
    *held(&desk.shortcut) = state;
    band::keys_again(app);
}

/// Brings the window to the front, ready to talk.
pub fn talk(app: &AppHandle) {
    let Some(id) = app.state::<Desk>().favorite() else {
        window::home(app).ok();
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if window::open(&app, &id, None).await.is_err() {
            window::trouble(&app, "unreachable");
        } else if let Some(window) = window::of_instance(&app, &id) {
            window::tell(&window, &serde_json::json!({ "talk": true }));
        }
    });
}

#[cfg(target_os = "linux")]
mod portal {
    use std::sync::Mutex;

    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::StreamExt as _;
    use tauri::async_runtime::JoinHandle;
    use tauri::{AppHandle, Manager as _};

    use crate::desk::{Desk, ShortcutState, held};
    use crate::texts::text;

    /// What listens now. The keys go with it.
    static LISTENS: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

    pub fn apply(app: &AppHandle, keys: Option<String>) {
        if let Some(before) = held(&LISTENS).take() {
            before.abort();
        }
        let state = |app: &AppHandle, state| {
            *held(&app.state::<Desk>().shortcut) = state;
            crate::window::changed(app);
        };
        let Some(keys) = keys else {
            state(app, ShortcutState::Off);
            return;
        };
        let app = app.clone();
        *held(&LISTENS) = Some(tauri::async_runtime::spawn(async move {
            // Asked once. A system that refuses, or has no such thing, is not asked again by itself.
            if listen(&app, &trigger(&keys), || state(&app, ShortcutState::System))
                .await
                .is_err()
            {
                state(&app, ShortcutState::Missing);
            }
        }));
    }

    /// `CommandOrControl+Shift+Space` as the freedesktop shortcuts are written: `CTRL+SHIFT+space`.
    fn trigger(keys: &str) -> String {
        keys.split('+')
            .map(|key| match key {
                "CommandOrControl" => "CTRL".to_owned(),
                "Shift" | "Alt" => key.to_uppercase(),
                key => key.to_lowercase(),
            })
            .collect::<Vec<_>>()
            .join("+")
    }

    async fn listen(app: &AppHandle, keys: &str, ready: impl FnOnce()) -> ashpd::Result<()> {
        // The system knows a program by its desktop file; one that runs without it is asked all the same.
        if let Ok(id) = ashpd::AppID::try_from(app.config().identifier.as_str()) {
            ashpd::register_host_app(id).await.ok();
        }
        let shortcuts = GlobalShortcuts::new().await?;
        let session = shortcuts.create_session(Default::default()).await?;
        let mut pressed = Box::pin(shortcuts.receive_activated().await?);
        let talk = NewShortcut::new("talk", text("tray.talk")).preferred_trigger(keys);
        shortcuts
            .bind_shortcuts(&session, &[talk], None, Default::default())
            .await?
            .response()?;
        ready();
        while pressed.next().await.is_some() {
            super::talk(app);
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn keys_are_written_as_the_system_reads_them() {
            assert_eq!(super::trigger("CommandOrControl+Shift+Space"), "CTRL+SHIFT+space");
            assert_eq!(super::trigger("Alt+Space"), "ALT+space");
        }
    }
}
