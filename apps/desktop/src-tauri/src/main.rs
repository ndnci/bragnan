//! Bragnan on a computer (ADR-0143): a window on the instance itself, an icon by the clock, a shortcut from
//! anywhere and notifications. The interface is always the one of the server.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod band;
mod desk;
mod dictate;
mod here;
mod home;
mod leave;
mod notes;
mod phrase;
#[cfg_attr(not(any(target_os = "linux", windows)), path = "screen/none.rs")]
mod screen;
mod shortcut;
mod texts;
mod tray;
mod typing;
mod update;
mod window;
mod work;

use std::sync::atomic::Ordering;

use bragnan_paired::pair;
use tauri::{AppHandle, Manager as _, RunEvent, Url};
use tauri_plugin_deep_link::DeepLinkExt as _;
use tauri_plugin_global_shortcut::ShortcutState;
use tauri_plugin_window_state::StateFlags;

use desk::Desk;

/// Started with the computer: no window.
const HIDDEN: &str = "--hidden";

/// Opens the app's own window: the way to it where the desktop shows no icon by the clock.
const OPTIONS: &str = "--options";

const HELP: &str = "\
Bragnan on this computer. Started alone, it opens your Bragnan.

  bragnan-desktop --options    connections and options
  bragnan-desktop uninstall    remove the app from this computer: it asks first
  bragnan-desktop --hidden     start without a window
  bragnan-desktop --version
  bragnan-desktop --help
";

/// What a terminal is answered without opening anything.
fn answer(args: &[String]) -> Option<String> {
    match args.get(1)?.as_str() {
        "--help" | "-h" | "help" => Some(HELP.to_owned()),
        "--version" | "-V" => Some(concat!("bragnan-desktop ", env!("CARGO_PKG_VERSION"), "\n").to_owned()),
        _ => None,
    }
}

fn opens(app: &AppHandle, args: &[String]) {
    if leave::asked(args) {
        leave::ask(app);
    } else if args.iter().any(|a| a == OPTIONS) {
        window::home(app).ok();
    } else if !args.iter().any(|a| a.starts_with("bragnan://") || a == HIDDEN) {
        tray::open(app, None);
    }
}

fn links(app: &AppHandle, urls: &[Url]) {
    if let Some(link) = urls.iter().find_map(|u| pair::read_link(u.as_str())) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { home::linked(&app, link).await });
    }
}

fn start(app: &AppHandle) -> anyhow::Result<()> {
    let folder = app.path().app_data_dir()?;
    app.manage(here::Here::new(folder.join("here")));
    let desk = Desk::new(folder)?;
    let ids: Vec<String> = desk.sessions().into_iter().map(|s| s.instance_id).collect();
    let listens = desk.options().listens;
    app.manage(desk);
    app.manage(work::Works::default());
    app.manage(band::Band::default());
    app.manage(dictate::Dictation::default());
    let icon = tray::build(app).is_ok();
    app.state::<Desk>().icon.store(icon, Ordering::Relaxed);
    shortcut::apply(app);
    for id in &ids {
        notes::watch(app, id);
        work::start(app, id);
    }
    here::wake(app);
    // The link of a program that was not installed by a package has to be declared by itself.
    #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
    app.deep_link().register_all().ok();
    let here = app.clone();
    app.deep_link()
        .on_open_url(move |event| links(&here, &event.urls()));
    let first = app.deep_link().get_current().ok().flatten().unwrap_or_default();
    if first.is_empty() {
        opens(app, &std::env::args().collect::<Vec<_>>());
    } else {
        links(app, &first);
    }
    // Without an icon, nothing would show that the app runs, nor stop it.
    if app.state::<Desk>().keeps() {
        for id in ids.iter().filter(|id| listens.contains(*id)) {
            phrase::waits(app, id);
        }
    }
    Ok(())
}

fn main() {
    if let Some(says) = answer(&std::env::args().collect::<Vec<_>>()) {
        // Written without `print!`, which stops the program when nobody reads.
        std::io::Write::write_all(&mut std::io::stdout(), says.as_bytes()).ok();
        return;
    }
    let app = tauri::Builder::default()
        // First: a second start gives its link to the one that runs, then ends.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            opens(app, &args);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::Builder::new().args([HIDDEN]).build())
        .plugin(
            // Not whether it was seen: with the computer, the app starts without a window.
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::all() - StateFlags::VISIBLE)
                .with_denylist(&[window::HOME, work::QUESTIONS, band::BAND, dictate::BAND])
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, keys, event| {
                    let down = event.state() == ShortcutState::Pressed;
                    if band::stops(keys) {
                        if !down {
                            return;
                        }
                        // Not here: it gives the keys back, and what listens to the keyboard on Linux is what
                        // waits for this to end. Both would wait for ever.
                        let app = app.clone();
                        tauri::async_runtime::spawn_blocking(move || work::take_back(&app));
                    } else if let Some(what) = shortcut::which(app, keys) {
                        shortcut::does(app, what, down);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            home::look,
            home::connect,
            home::use_code,
            home::accept,
            home::cancel,
            home::open,
            home::forget,
            home::set_option,
            home::update,
            here::here_needs,
            here::here_install,
            here::here_restart,
            here::here_later,
            here::here_account,
            here::here_open,
            here::here_start,
            here::here_copy,
            here::here_remove,
            here::here_phone,
            here::here_log,
            update::update_now,
            leave::uninstall,
            work::work,
            work::work_on,
            work::work_off,
            work::work_folder,
            work::work_program,
            work::work_sure,
            work::work_change,
            work::work_remove,
            work::work_pause,
            work::work_screen,
            work::work_hands,
            work::work_agent,
            work::question,
            work::answer,
            band::hands,
            band::hands_off,
            band::hands_shown,
            dictate::dictation,
            dictate::dictation_began,
            dictate::dictation_failed,
            dictate::dictation_done,
            dictate::dictation_cancel,
            dictate::dictation_settings,
            dictate::dictated,
        ])
        .setup(|app| Ok(start(app.handle())?))
        .build(tauri::generate_context!());
    match app {
        Ok(app) => {
            let code = app.run_return(|app, event| match event {
                // The last window closed: the icon by the clock stays, unless the person chose otherwise.
                RunEvent::ExitRequested { api, code: None, .. }
                    if app.state::<Desk>().keeps() || here::needs_app(app) =>
                {
                    api.prevent_exit();
                }
                #[cfg(target_os = "macos")]
                RunEvent::Reopen { .. } => tray::open(app, None),
                _ => {}
            });
            leave::last();
            std::process::exit(code);
        }
        Err(e) => {
            eprintln!("bragnan-desktop: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_is_answered_without_a_window() {
        let said = |arg: &str| answer(&["bragnan-desktop".to_owned(), arg.to_owned()]);
        assert!(said("--help").unwrap().contains("bragnan-desktop uninstall"));
        assert!(said("--version").unwrap().contains(env!("CARGO_PKG_VERSION")));
        assert!(said(HIDDEN).is_none());
        assert!(said("uninstall").is_none());
        assert!(answer(&["bragnan-desktop".to_owned()]).is_none());
    }
}
