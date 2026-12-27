//! What the app keeps on this computer: the instances it is connected to, and the person's options.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use anyhow::{Context as _, Result};
use bragnan_computer::journal;
use bragnan_paired::pair::{Discovery, Link};
use bragnan_paired::store::{Session, Store, private};
use bragnan_paired::{Program, http};
use serde::{Deserialize, Serialize};
use tauri::Url;

pub static DESKTOP: Program = Program {
    agent: concat!("bragnan-desktop/", env!("CARGO_PKG_VERSION")),
    kind: "desktop",
    other_kind: "this code is for another kind of device: choose Computer",
    pair_first: "connect it in the app",
    pair_again: "connect it again in the app",
};

/// The keys that can be chosen, as Tauri names them. The first is the one to begin with.
pub const SHORTCUTS: [&str; 5] = [
    "CommandOrControl+Shift+Space",
    "CommandOrControl+Alt+Space",
    "CommandOrControl+Shift+B",
    "Alt+Space",
    "Alt+Shift+Space",
];
/// Those to dictate in any program, and to ask about what is selected (ADR-0206). No list has the keys of another: what
/// is chosen in one never takes them from the others.
pub const DICTATES: [&str; 5] = [
    "CommandOrControl+Alt+D",
    "CommandOrControl+Shift+D",
    "Alt+Shift+D",
    "F8",
    "F9",
];
pub const ASKS: [&str; 5] = [
    "CommandOrControl+Alt+A",
    "CommandOrControl+Shift+A",
    "Alt+Shift+A",
    "F6",
    "F7",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// The instance opened last.
    pub last: Option<String>,
    pub notifications: bool,
    /// Closing the window leaves the app by the clock.
    pub keep: bool,
    /// One of [`SHORTCUTS`], or none.
    pub shortcut: Option<String>,
    /// One of [`DICTATES`]. None until the person chooses.
    pub dictation: Option<String>,
    /// One of [`ASKS`]. None until the person chooses.
    pub ask: Option<String>,
    /// It was said once that the app stays by the clock.
    pub said_it_stays: bool,
    /// The instances whose window listens for the person's phrase (ADR-0146), also when the app starts without one.
    pub listens: BTreeSet<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            last: None,
            notifications: true,
            keep: true,
            shortcut: Some(SHORTCUTS[0].to_owned()),
            dictation: None,
            ask: None,
            said_it_stays: false,
            listens: BTreeSet::new(),
        }
    }
}

/// The browser is open on an instance, and the app waits for its code.
#[derive(Debug, Clone)]
pub struct Asked {
    pub url: String,
    pub who: Discovery,
    pub verifier: String,
    /// What the browser was sent to.
    pub page: String,
}

/// Why the shortcut does not work, as the page's texts name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutState {
    Works,
    /// The system chooses the keys, and asks the person.
    #[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "only Wayland says it"))]
    System,
    Taken,
    #[cfg_attr(not(target_os = "linux"), expect(dead_code, reason = "only Wayland says it"))]
    Missing,
    Off,
}

pub struct Desk {
    pub http: reqwest::Client,
    folder: PathBuf,
    options: Mutex<Options>,
    pub asked: Mutex<Option<Asked>>,
    /// A link that nobody here asked for: the person decides.
    pub offered: Mutex<Option<Link>>,
    /// The instance just connected: whether it may also work on this computer is asked, then it opens.
    pub fresh: Mutex<Option<String>>,
    /// The instance whose rights on this computer the page has to show, once.
    pub rights_of: Mutex<Option<String>>,
    /// The page has to ask whether to take the app off this computer, once.
    pub leaving: Mutex<bool>,
    /// The code of the last trouble, for the page.
    pub trouble: Mutex<Option<&'static str>>,
    /// The address of the instance that closed the session of this computer, to connect it again.
    pub closed: Mutex<Option<String>>,
    pub unread: Mutex<HashMap<String, i64>>,
    pub watched: Mutex<HashSet<String>>,
    /// When the session of a window was last renewed.
    pub entered: Mutex<HashMap<String, Instant>>,
    /// Of each kind of keys, in the order of [`crate::shortcut::What`].
    pub shortcuts: Mutex<[ShortcutState; 3]>,
    /// What a person selected in another program, for the page of this instance once it is there.
    pub about: Mutex<Option<(String, String)>>,
    /// What the window of each instance said last of the phrase it listens for: whether it does, or was paused.
    pub listening: Mutex<HashMap<String, bool>>,
    /// The version of an instance that is later than this app.
    pub newer: Mutex<Option<String>>,
    /// This desktop has a place for the icon.
    pub icon: AtomicBool,
}

/// A lock whose holder panicked still holds what it held.
pub fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name of an instance's folder comes from a server: a UUID, or nothing.
pub fn is_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// The name people know a server by.
pub fn host(url: &str) -> String {
    let Ok(read) = Url::parse(url) else {
        return url.to_owned();
    };
    match (read.host_str(), read.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (Some(host), None) => host.to_owned(),
        _ => url.to_owned(),
    }
}

/// Removes the folder of an instance, but for the journal of what it asked of this computer (ADR-0144): an
/// instance that closes the session does not take the trace away.
fn forgotten(place: &Path) {
    let work = place.join("computer");
    if journal::read(&work).is_ok_and(|j| j.lines.is_empty()) {
        fs::remove_dir_all(place).ok();
        return;
    }
    journal::keep_only(&work).ok();
    for entry in fs::read_dir(place).into_iter().flatten().flatten() {
        let path = entry.path();
        if path != work {
            fs::remove_dir_all(&path).or_else(|_| fs::remove_file(&path)).ok();
        }
    }
}

/// What the window of a forgotten instance wrote while it closed: nothing of it stays.
fn clear(folder: &Path) {
    for entry in fs::read_dir(folder.join("instances"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let place = entry.path();
        if entry.file_name().to_str().is_some_and(is_id) && !place.join("session.json").exists() {
            forgotten(&place);
        }
    }
}

impl Desk {
    pub fn new(folder: PathBuf) -> Result<Self> {
        let options = fs::read_to_string(folder.join("options.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        clear(&folder);
        Ok(Self {
            http: http::plain_client(&DESKTOP)?,
            folder,
            options: Mutex::new(options),
            asked: Mutex::default(),
            offered: Mutex::default(),
            fresh: Mutex::default(),
            rights_of: Mutex::default(),
            leaving: Mutex::default(),
            trouble: Mutex::default(),
            closed: Mutex::default(),
            unread: Mutex::default(),
            watched: Mutex::default(),
            entered: Mutex::default(),
            shortcuts: Mutex::new([ShortcutState::Off; 3]),
            about: Mutex::default(),
            listening: Mutex::default(),
            newer: Mutex::default(),
            icon: AtomicBool::new(false),
        })
    }

    pub fn options(&self) -> Options {
        held(&self.options).clone()
    }

    /// Whether the app goes on without a window: never where nothing would show that it runs.
    pub fn keeps(&self) -> bool {
        self.icon.load(Ordering::Relaxed) && self.options().keep
    }

    /// Changes the options and keeps them.
    pub fn change(&self, change: impl FnOnce(&mut Options)) -> Result<()> {
        let mut options = held(&self.options);
        change(&mut options);
        fs::create_dir_all(&self.folder)?;
        let beside = self.folder.join("options.tmp");
        let mut file = private().open(&beside)?;
        file.write_all(serde_json::to_string_pretty(&*options)?.as_bytes())?;
        file.sync_all()?;
        fs::rename(&beside, self.folder.join("options.json")).context("the options could not be kept")
    }

    /// The folder of an instance: its tokens, and what its window keeps.
    fn place(&self, id: &str) -> Result<PathBuf> {
        anyhow::ensure!(is_id(id), "not an instance");
        Ok(self.folder.join("instances").join(id))
    }

    pub fn store(&self, id: &str) -> Result<Store> {
        Ok(Store::new(self.place(id)?, &DESKTOP))
    }

    pub fn window_data(&self, id: &str) -> Result<PathBuf> {
        Ok(self.place(id)?.join("window"))
    }

    /// The instances this computer is connected to, by name.
    pub fn sessions(&self) -> Vec<Session> {
        let mut all: Vec<Session> = fs::read_dir(self.folder.join("instances"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| self.store(entry.file_name().to_str()?).ok()?.load().ok())
            .collect();
        all.sort_by_key(|s| host(&s.url));
        all
    }

    /// The one to open: the last, or any.
    pub fn favorite(&self) -> Option<String> {
        let all = self.sessions();
        let last = self.options().last;
        all.iter()
            .find(|s| Some(&s.instance_id) == last.as_ref())
            .or(all.first())
            .map(|s| s.instance_id.clone())
    }

    /// Removes an instance from this computer: its tokens now, and what its window kept as far as the
    /// system lets go of it.
    pub fn forget(&self, id: &str) -> Result<()> {
        self.store(id)?.forget()?;
        held(&self.unread).remove(id);
        held(&self.entered).remove(id);
        held(&self.listening).remove(id);
        if self.options().listens.contains(id) {
            self.change(|o| o.listens.retain(|other| other != id)).ok();
        }
        forgotten(&self.place(id)?);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ID: &str = "0195a5a0-0000-7000-8000-000000000001";

    fn desk(name: &str) -> Desk {
        let folder = std::env::temp_dir().join(format!("bragnan-desktop-{name}-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        Desk::new(folder).unwrap()
    }

    fn session(id: &str, url: &str) -> Session {
        Session {
            url: url.to_owned(),
            instance_id: id.to_owned(),
            fingerprint: "SHA256:x".to_owned(),
            id: None,
            token: "t".to_owned(),
            expires_at: "2027-01-01T00:00:00Z".to_owned(),
            refresh_token: "r".to_owned(),
        }
    }

    #[test]
    fn a_server_cannot_name_a_folder_elsewhere() {
        assert!(is_id(ID));
        for bad in [
            "",
            "..",
            "../../x",
            "0195a5a0/0000-7000-8000-000000000001",
            &"a".repeat(36),
        ] {
            assert!(!is_id(bad), "{bad}");
        }
        assert!(desk("place").store("../x").is_err());
    }

    #[test]
    fn instances_are_kept_apart_and_forgotten_whole() {
        let desk = desk("forget");
        let other = ID.replace("01", "02");
        desk.store(ID)
            .unwrap()
            .save(&session(ID, "https://b.example"))
            .unwrap();
        desk.store(&other)
            .unwrap()
            .save(&session(&other, "https://a.example:8443"))
            .unwrap();
        let names: Vec<String> = desk.sessions().iter().map(|s| host(&s.url)).collect();
        assert_eq!(names, ["a.example:8443", "b.example"]);
        desk.change(|o| o.last = Some(ID.to_owned())).unwrap();
        assert_eq!(desk.favorite().as_deref(), Some(ID));
        desk.forget(ID).unwrap();
        assert_eq!(desk.favorite(), Some(other.clone()));
        // Its window was still writing.
        fs::create_dir_all(desk.window_data(ID).unwrap()).unwrap();
        let again = Desk::new(desk.folder.clone()).unwrap();
        assert!(!again.place(ID).unwrap().exists());
        assert_eq!(again.sessions().len(), 1);
        // What was asked of this computer stays, and nothing else.
        let work = again.place(&other).unwrap().join("computer");
        journal::Journal::new(&work)
            .add(1, "read /home/ada/a", "done")
            .unwrap();
        fs::write(work.join("rights.json"), "{}").unwrap();
        again.forget(&other).unwrap();
        assert!(again.sessions().is_empty());
        assert!(!work.join("rights.json").exists());
        assert_eq!(journal::read(&work).unwrap().lines.len(), 1);
        fs::remove_dir_all(&desk.folder).unwrap();
    }

    #[test]
    fn options_are_read_again_and_a_broken_file_gives_the_first_ones() {
        let first = desk("options");
        first.change(|o| o.notifications = false).unwrap();
        assert!(!Desk::new(first.folder.clone()).unwrap().options().notifications);
        fs::write(first.folder.join("options.json"), "{").unwrap();
        assert_eq!(
            Desk::new(first.folder.clone()).unwrap().options(),
            Options::default()
        );
        fs::remove_dir_all(&first.folder).unwrap();
    }
}
