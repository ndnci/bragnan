//! Takes this app off the computer (ADR-0143): the program, its connections and all it kept here. Only the
//! person can ask for it, in the app's own window; `bragnan-desktop uninstall` opens that question.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use bragnan_paired::http::Client;
use serde::Serialize;
use serde_json::Value;
use tauri::utils::config::BundleType;
use tauri::utils::platform::{bundle_type, current_exe};
use tauri::{AppHandle, Manager as _};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_deep_link::DeepLinkExt as _;

use crate::desk::{Desk, held};
use crate::home::Trouble;
use crate::{here, window, work};

/// What opens the question from a terminal, with or without the dashes.
const WORDS: [&str; 2] = ["uninstall", "--uninstall"];
/// A server that does not answer does not keep the app here: its person closes the session there.
const ANSWERS: Duration = Duration::from_secs(10);

/// How the program itself goes away, as the page's texts name it (`uninstall.how`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "way", content = "path", rename_all = "snake_case")]
pub enum Way {
    /// By the system, which has it as a package and asks for the password.
    Package,
    /// It is this file.
    File(PathBuf),
    /// By the uninstaller that Windows starts too.
    Uninstaller(PathBuf),
    /// By the person: macOS keeps the Trash to itself.
    Trash(PathBuf),
    /// Nothing says where it comes from (a build of one's own): only what it kept is removed.
    Unknown,
}

/// What is left to do once every window is closed: nothing is written after that.
struct Last {
    way: Way,
    folders: Vec<PathBuf>,
}
static LAST: OnceLock<Last> = OnceLock::new();

pub fn asked(args: &[String]) -> bool {
    args.iter().skip(1).any(|a| WORDS.contains(&a.as_str()))
}

/// Opens the app's own window on the question.
pub fn ask(app: &AppHandle) {
    *held(&app.state::<Desk>().leaving) = true;
    window::home(app).ok();
}

pub fn way() -> Way {
    let exe = current_exe().unwrap_or_default();
    // Said by the AppImage itself (`app.env()` only has it on Linux).
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    way_of(bundle_type(), &exe, appimage)
}

fn way_of(bundle: Option<BundleType>, exe: &Path, appimage: Option<PathBuf>) -> Way {
    match bundle {
        Some(BundleType::Deb | BundleType::Rpm) => Way::Package,
        Some(BundleType::AppImage) => appimage.map_or(Way::Unknown, Way::File),
        Some(BundleType::Nsis) => Way::Uninstaller(exe.with_file_name("uninstall.exe")),
        // Bragnan.app/Contents/MacOS/bragnan-desktop
        Some(BundleType::App) => exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .map_or(Way::Unknown, |p| Way::Trash(p.to_owned())),
        _ => Way::Unknown,
    }
}

/// The person agreed. What can be refused comes first: until then, nothing has changed.
#[tauri::command]
pub async fn uninstall(app: AppHandle) -> Result<(), Trouble> {
    if work::state(&app).is_some_and(|s| s.now.is_some()) {
        return Err("uninstall_working");
    }
    let way = way();
    if way == Way::Package {
        tauri::async_runtime::spawn_blocking(package)
            .await
            .map_err(|_| "uninstall")??;
    }
    let desk = app.state::<Desk>();
    for session in desk.sessions() {
        let id = session.instance_id;
        if let Ok(mut client) = desk.store(&id).and_then(Client::open) {
            tokio::time::timeout(ANSWERS, client.post("/api/v1/auth/logout", &Value::Null))
                .await
                .ok();
        }
        window::leave(&app, &id);
    }
    // A Bragnan of this computer stays with all it holds, turned off: it is removed on its own, before.
    if here::stops_with_app(&app) {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || here::stop(&app))
            .await
            .ok();
    }
    app.autolaunch().disable().ok();
    app.deep_link().unregister("bragnan").ok();
    #[cfg(target_os = "linux")]
    if let (Ok(data), Ok(exe)) = (app.path().data_dir(), current_exe())
        && let Some(file) = handler(&data, &exe)
    {
        std::fs::remove_file(file).ok();
    }
    LAST.set(Last {
        way,
        folders: folders(&app),
    })
    .ok();
    app.exit(0);
    Ok(())
}

/// What declared the links of the app (`register_all`): it would stay among the programs, and start nothing.
#[cfg(target_os = "linux")]
fn handler(data: &Path, exe: &Path) -> Option<PathBuf> {
    let name = exe.file_name()?.to_str()?;
    Some(data.join("applications").join(format!("{name}-handler.desktop")))
}

/// The folders of the app, each in its own name.
fn folders(app: &AppHandle) -> Vec<PathBuf> {
    let paths = app.path();
    let mut all: Vec<PathBuf> = [
        paths.app_data_dir(),
        paths.app_local_data_dir(),
        paths.app_config_dir(),
        paths.app_cache_dir(),
        paths.app_log_dir(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|folder| own(&folder, &app.config().identifier))
    .collect();
    all.sort();
    all.dedup();
    all
}

/// The part of `folder` that has the name of the app: nothing above it is ever removed.
fn own(folder: &Path, identifier: &str) -> Option<PathBuf> {
    folder
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == identifier))
        .map(Path::to_owned)
}

/// Once every window is closed and the app has written its last word.
pub fn last() {
    let Some(Last { way, folders }) = LAST.get() else {
        return;
    };
    for folder in folders {
        // The engine of the windows lets go of its files a moment after them: a few tries, then it is left.
        for _ in 0..10 {
            if std::fs::remove_dir_all(folder).is_ok() || !folder.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    match way {
        Way::File(file) => drop(std::fs::remove_file(file)),
        Way::Uninstaller(program) => drop(Command::new(program).arg("/S").spawn()),
        Way::Trash(app) => drop(Command::new("open").arg("-R").arg(app).status()),
        Way::Package | Way::Unknown => {}
    }
}

/// The package this program is in, removed by the system, which asks for the password itself.
fn package() -> Result<(), Trouble> {
    let exe = current_exe().map_err(|_| "uninstall")?;
    let (owner, remove): (_, [&str; 2]) = match bundle_type() {
        Some(BundleType::Deb) => (
            Command::new("dpkg-query").arg("--search").arg(&exe).output(),
            ["dpkg", "--remove"],
        ),
        _ => (
            Command::new("rpm")
                .args(["--query", "--queryformat", "%{NAME}", "--file"])
                .arg(&exe)
                .output(),
            ["rpm", "--erase"],
        ),
    };
    let owner = owner.ok().filter(|o| o.status.success()).ok_or("uninstall")?;
    let name = name_of(&String::from_utf8_lossy(&owner.stdout)).ok_or("uninstall")?;
    match Command::new("pkexec").args(remove).arg(name).status() {
        Ok(status) if status.success() => Ok(()),
        // The person closed the question.
        Ok(status) if status.code() == Some(126) => Err("uninstall_declined"),
        _ => Err("uninstall"),
    }
}

/// `bragnan: /usr/bin/bragnan-desktop` for dpkg, `bragnan` for rpm. One package, or nothing is removed.
fn name_of(owner: &str) -> Option<String> {
    let mut lines = owner.trim().lines();
    let name = lines.next()?.split(": ").next()?.trim();
    let plain = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-._:".contains(c));
    (plain && lines.next().is_none()).then(|| name.to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn args(all: &[&str]) -> Vec<String> {
        all.iter().map(|a| (*a).to_owned()).collect()
    }

    #[test]
    fn a_terminal_can_ask_for_it() {
        assert!(asked(&args(&["bragnan-desktop", "uninstall"])));
        assert!(asked(&args(&["bragnan-desktop", "--uninstall"])));
        assert!(!asked(&args(&["bragnan-desktop"])));
        // Not because of where the program is.
        assert!(!asked(&args(&["uninstall", "--hidden"])));
    }

    #[test]
    fn it_goes_the_way_it_came() {
        let exe = Path::new("/usr/bin/bragnan-desktop");
        assert_eq!(way_of(Some(BundleType::Deb), exe, None), Way::Package);
        assert_eq!(way_of(Some(BundleType::Rpm), exe, None), Way::Package);
        let file = PathBuf::from("/home/ada/Bragnan.AppImage");
        assert_eq!(
            way_of(Some(BundleType::AppImage), exe, Some(file.clone())),
            Way::File(file)
        );
        assert_eq!(way_of(Some(BundleType::AppImage), exe, None), Way::Unknown);
        assert_eq!(
            way_of(
                Some(BundleType::App),
                Path::new("/Applications/Bragnan.app/Contents/MacOS/bragnan-desktop"),
                None
            ),
            Way::Trash("/Applications/Bragnan.app".into())
        );
        assert_eq!(way_of(None, exe, None), Way::Unknown);
    }

    #[test]
    fn only_folders_in_the_name_of_the_app_are_removed() {
        let id = "com.bragnan.desktop";
        assert_eq!(
            own(Path::new("/home/ada/.local/share/com.bragnan.desktop/logs"), id),
            Some("/home/ada/.local/share/com.bragnan.desktop".into())
        );
        assert_eq!(own(Path::new("/home/ada/.config"), id), None);
        assert_eq!(own(Path::new("/home/ada/.config/bragnan"), id), None);
    }

    #[test]
    fn the_package_is_the_one_the_system_names() {
        assert_eq!(
            name_of("bragnan: /usr/bin/bragnan-desktop\n").as_deref(),
            Some("bragnan")
        );
        assert_eq!(name_of("bragnan").as_deref(), Some("bragnan"));
        assert_eq!(name_of(""), None);
        assert_eq!(name_of("--all: /usr/bin/bragnan-desktop"), None);
        assert_eq!(name_of("a: /x\nb: /x"), None);
    }

    #[test]
    fn each_way_and_trouble_has_its_text() {
        let texts: Value =
            serde_json::from_str(include_str!("../../../../packages/i18n/messages/desktop/en.json")).unwrap();
        for way in [
            Way::Package,
            Way::File("/a".into()),
            Way::Uninstaller("/a".into()),
            Way::Trash("/a".into()),
            Way::Unknown,
        ] {
            let said = serde_json::to_value(&way).unwrap();
            let name = said["way"].as_str().unwrap();
            assert!(texts["uninstall"]["how"][name].is_string(), "{name}");
        }
        for code in ["uninstall", "uninstall_working", "uninstall_declined"] {
            assert!(texts["errors"][code].is_string(), "{code}");
        }
    }
}
