//! The keys that bring Bragnan from any program. On Wayland no program may listen to the keyboard: the
//! system does it, asks the person, and its settings change the keys.

use tauri::{AppHandle, Manager as _};
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, Shortcut};

use crate::desk::{ASKS, DICTATES, Desk, Options, SHORTCUTS, ShortcutState, held};
use crate::{band, dictate, typing, window};

/// What keys are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Talk,
    /// ADR-0206.
    Dictate,
    Ask,
}

impl What {
    pub const ALL: [Self; 3] = [Self::Talk, Self::Dictate, Self::Ask];

    /// Those that can be chosen.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Talk => &SHORTCUTS,
            Self::Dictate => &DICTATES,
            Self::Ask => &ASKS,
        }
    }

    fn chosen(self, options: &Options) -> Option<&str> {
        let keys = match self {
            Self::Talk => &options.shortcut,
            Self::Dictate => &options.dictation,
            Self::Ask => &options.ask,
        };
        keys.as_deref().filter(|k| self.keys().contains(k))
    }
}

/// Takes the keys of the options, or leaves them.
pub fn apply(app: &AppHandle) {
    let desk = app.state::<Desk>();
    let options = desk.options();
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let keys = What::ALL
            .into_iter()
            // What is selected in another program cannot be read there.
            .filter(|what| *what != What::Ask)
            .filter_map(|what| Some((what, what.chosen(&options)?.to_owned())))
            .collect();
        portal::apply(app, keys);
        return;
    }
    let keyboard = app.global_shortcut();
    keyboard.unregister_all().ok();
    let states = What::ALL.map(|what| match what.chosen(&options) {
        None => ShortcutState::Off,
        Some(keys) => match keyboard.register(keys) {
            Ok(()) => ShortcutState::Works,
            Err(_) => ShortcutState::Taken,
        },
    });
    *held(&desk.shortcuts) = states;
    band::keys_again(app);
}

/// What these keys were chosen for.
pub fn which(app: &AppHandle, keys: &Shortcut) -> Option<What> {
    let options = app.state::<Desk>().options();
    What::ALL.into_iter().find(|what| {
        what.chosen(&options)
            .and_then(|k| k.parse::<Shortcut>().ok())
            .is_some_and(|k| k == *keys)
    })
}

/// They were pressed, or let go.
pub fn does(app: &AppHandle, what: What, down: bool) {
    match (what, down) {
        (What::Talk, true) => talk(app),
        (What::Ask, true) => ask(app),
        (What::Dictate, down) => dictate::key(app, down),
        (_, false) => {}
    }
}

/// Brings the window to the front with what is selected in the program that was there, for the person to ask about it.
fn ask(app: &AppHandle) {
    let Some(id) = app.state::<Desk>().favorite() else {
        window::home(app).ok();
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Before the window comes: it is of the program that still has the keyboard.
        let Some(text) = typing::selected(&app).await else {
            return talk(&app);
        };
        if window::about(&app, &id, text).await.is_err() {
            window::trouble(&app, "unreachable");
        }
    });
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

    use super::What;
    use crate::desk::{Desk, ShortcutState, held};
    use crate::texts::text;

    /// What listens now. The keys go with it.
    static LISTENS: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

    /// The name the system knows them by, and what it tells the person.
    fn named(what: What) -> (&'static str, String) {
        match what {
            What::Talk => ("talk", text("tray.talk")),
            What::Dictate => ("dictate", text("options.dictation")),
            What::Ask => ("ask", text("options.ask")),
        }
    }

    pub fn apply(app: &AppHandle, keys: Vec<(What, String)>) {
        if let Some(before) = held(&LISTENS).take() {
            before.abort();
        }
        let asked: Vec<What> = keys.iter().map(|(what, _)| *what).collect();
        let state = move |app: &AppHandle, state| {
            *held(&app.state::<Desk>().shortcuts) = What::ALL.map(|what| match asked.contains(&what) {
                true => state,
                false => ShortcutState::Off,
            });
            crate::window::changed(app);
        };
        if keys.is_empty() {
            state(app, ShortcutState::Off);
            return;
        }
        let app = app.clone();
        *held(&LISTENS) = Some(tauri::async_runtime::spawn(async move {
            // Asked once. A system that refuses, or has no such thing, is not asked again by itself.
            if listen(&app, &keys, || state(&app, ShortcutState::System))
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

    async fn listen(app: &AppHandle, keys: &[(What, String)], ready: impl FnOnce()) -> ashpd::Result<()> {
        // The system knows a program by its desktop file; one that runs without it is asked all the same.
        if let Ok(id) = ashpd::AppID::try_from(app.config().identifier.as_str()) {
            ashpd::register_host_app(id).await.ok();
        }
        let shortcuts = GlobalShortcuts::new().await?;
        let session = shortcuts.create_session(Default::default()).await?;
        let mut pressed = Box::pin(shortcuts.receive_activated().await?);
        let mut left = Box::pin(shortcuts.receive_deactivated().await?);
        let asked: Vec<NewShortcut> = keys
            .iter()
            .map(|(what, keys)| {
                let (id, says) = named(*what);
                NewShortcut::new(id, says).preferred_trigger(trigger(keys).as_str())
            })
            .collect();
        shortcuts
            .bind_shortcuts(&session, &asked, None, Default::default())
            .await?
            .response()?;
        ready();
        loop {
            let (id, down) = tokio::select! {
                Some(on) = pressed.next() => (on.shortcut_id().to_owned(), true),
                Some(off) = left.next() => (off.shortcut_id().to_owned(), false),
                else => return Ok(()),
            };
            if let Some(what) = What::ALL.into_iter().find(|what| named(*what).0 == id) {
                super::does(app, what, down);
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_choice_takes_the_keys_of_another() {
        let mut all: Vec<Shortcut> = What::ALL
            .into_iter()
            .flat_map(What::keys)
            .filter_map(|k| k.parse().ok())
            .collect();
        let known = SHORTCUTS.len() + DICTATES.len() + ASKS.len();
        assert_eq!(all.len(), known, "each is one that the system knows");
        assert!(!all.iter().any(band::stops));
        all.sort_by_key(Shortcut::id);
        all.dedup();
        assert_eq!(all.len(), known);
    }

    #[test]
    fn dictating_and_asking_wait_for_a_choice() {
        let mut options = Options::default();
        assert_eq!(What::Dictate.chosen(&options), None);
        assert_eq!(What::Ask.chosen(&options), None);
        options.dictation = Some("F8".to_owned());
        assert_eq!(What::Dictate.chosen(&options), Some("F8"));
        options.dictation = Some("Enter".to_owned());
        assert_eq!(What::Dictate.chosen(&options), None);
    }
}
