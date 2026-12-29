//! Bragnan itself on this computer (ADR-0231): the app prepares a Linux where the system has none of its own, runs
//! there the same installer as on a server, and keeps it on. Nothing is installed another way: updates, backups and
//! optional parts are those of any installation.

mod installer;
mod linux;
mod mac;
mod windows;

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead as _, BufReader, Read as _, Seek as _, SeekFrom, Write as _};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use bragnan_paired::store::private;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager as _, Url};
use tauri_plugin_autostart::ManagerExt as _;

use crate::desk::{Desk, held, host};
use crate::home::{self, Trouble};
use crate::texts::text;
use crate::{tray, window};
use installer::Line;

/// Where the installer puts Bragnan, in its own Linux or in this one.
const FOLDER: &str = "/opt/bragnan";
/// Short, and easy to remember. 3000 is what many programs take.
const PORT: u16 = 4242;
const GB: u64 = 1 << 30;
/// What Bragnan needs free, in GB.
const LEAST_FREE: u64 = 15;
/// The one-time link holds an hour (`bragnan admin bootstrap-token`): a new one is asked for a little before.
const LINK_HOLDS: Duration = Duration::from_secs(50 * 60);
/// Where Tailscale asks people to sign in: the only site a program of the installation may open.
const TAILSCALE: &str = "https://login.tailscale.com/";
/// How often the app looks whether the account was made, and until when.
const LOOKS: Duration = Duration::from_secs(3);
const LOOKS_UNTIL: Duration = Duration::from_secs(60 * 60);
/// What keeps the Linux of Windows on is started again when it ends, a few times and less and less often.
const HELD_AGAIN: [u64; 5] = [2, 10, 30, 120, 600];
/// It held: what ends after that counts from the start again.
const HELD: Duration = Duration::from_secs(30 * 60);
/// A computer that has just started has its programs to start too.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum System {
    /// A Linux of its own, in WSL 2.
    Windows,
    /// A small Linux machine, with Lima.
    Mac,
    /// This very system.
    Linux,
}

pub const SYSTEM: System = if cfg!(windows) {
    System::Windows
} else if cfg!(target_os = "macos") {
    System::Mac
} else {
    System::Linux
};

/// Why it stopped: a code of `errors` in the page's texts, and the words of the program that said it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stop {
    why: Trouble,
    said: Option<String>,
}

impl From<Trouble> for Stop {
    fn from(why: Trouble) -> Self {
        Self { why, said: None }
    }
}

impl From<anyhow::Error> for Stop {
    fn from(e: anyhow::Error) -> Self {
        Self {
            why: "here",
            said: Some(format!("{e:#}")),
        }
    }
}

/// What a step came to.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    Go,
    /// Windows has to restart first.
    Restart,
}

/// What the person ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub search: bool,
    /// Programs the assistant writes, and its browser.
    pub programs: bool,
    pub meaning: bool,
    pub voice: bool,
    pub count: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            search: true,
            programs: true,
            meaning: true,
            voice: false,
            count: true,
        }
    }
}

/// How far it is, kept from one start of the app to the next.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
enum Stage {
    #[default]
    None,
    /// Asked for, and not done: its Linux may be there already.
    Begun,
    /// Waiting for the restart of the computer, whose last start was then.
    Restart { started: u64 },
    /// Installed; `account` once somebody has an account there.
    Installed { account: bool },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    stage: Stage,
    choices: Choices,
    port: u16,
    /// The most the disk of its Linux may take here, in GB.
    room: u64,
    /// The address for the person's other devices, once there is one.
    outside: Option<String>,
    /// Removed, and what it held is still on this system: it can be installed again on it.
    left: bool,
}

impl Kept {
    /// Whether what is on this system, if anything is, was put there by this app.
    fn own(&self) -> bool {
        self.left || self.stage != Stage::None
    }

    /// Windows and a Mac delete it all; on Linux what it held stays, and is found again where it was.
    fn removed(&self, system: System) -> Self {
        let left = system == System::Linux;
        Self {
            left,
            port: if left { self.port } else { 0 },
            ..Self::default()
        }
    }
}

/// What the page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Now {
    /// Nothing of it is here.
    #[default]
    None,
    Installing {
        part: String,
        parts: Vec<&'static str>,
    },
    Restart,
    Failed(Stop),
    /// It runs, and nobody has an account there yet.
    Account,
    Starting,
    Running,
    Stopped,
    Copying,
    /// Tailscale waits for the person in the browser.
    Opening,
    Removing,
}

#[derive(Serialize)]
pub struct Look {
    system: System,
    now: Now,
    address: String,
    outside: Option<String>,
    choices: Choices,
    /// What the last copy was written to.
    copy: Option<PathBuf>,
    said: Option<String>,
    /// What no browser opened: the person opens it.
    page: Option<String>,
}

/// What this computer has for it.
#[derive(Debug, Serialize)]
pub struct Needs {
    /// Not known when this computer does not say it: that refuses nothing.
    memory_gb: Option<u64>,
    free_gb: Option<u64>,
    least_free_gb: u64,
    good_memory_gb: u64,
    /// It would run, slowly.
    little_memory: bool,
    /// It cannot be installed here.
    why_not: Option<Trouble>,
}

pub struct Here {
    folder: PathBuf,
    kept: Mutex<Kept>,
    now: Mutex<Now>,
    link: Mutex<Option<(String, Instant)>>,
    page: Mutex<Option<String>>,
    copy: Mutex<Option<PathBuf>>,
    /// What the program that failed last said, when Bragnan itself goes on.
    trouble: Mutex<Option<String>>,
    /// Something is being done: one thing at a time.
    busy: AtomicBool,
    /// The person asked it to stop: nothing starts it again.
    leaving: Arc<AtomicBool>,
    holder: Arc<Mutex<Option<Child>>>,
}

impl Here {
    pub fn new(folder: PathBuf) -> Self {
        let kept: Kept = fs::read_to_string(folder.join("here.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let now = match kept.stage {
            Stage::None => Now::None,
            // The app, or the computer, stopped in the middle.
            Stage::Begun => Now::Failed("here_interrupted".into()),
            Stage::Restart { .. } => Now::Restart,
            Stage::Installed { .. } => Now::Starting,
        };
        Self {
            folder,
            kept: Mutex::new(kept),
            now: Mutex::new(now),
            link: Mutex::default(),
            page: Mutex::default(),
            copy: Mutex::default(),
            trouble: Mutex::default(),
            busy: AtomicBool::new(false),
            leaving: Arc::default(),
            holder: Arc::default(),
        }
    }

    pub fn look(&self) -> Look {
        let kept = held(&self.kept).clone();
        Look {
            system: SYSTEM,
            now: held(&self.now).clone(),
            address: address(kept.port),
            outside: kept.outside,
            choices: kept.choices,
            copy: held(&self.copy).clone(),
            said: held(&self.trouble).clone(),
            page: held(&self.page).clone(),
        }
    }

    fn keep(&self, change: impl FnOnce(&mut Kept)) -> anyhow::Result<()> {
        let mut kept = held(&self.kept);
        change(&mut kept);
        fs::create_dir_all(&self.folder)?;
        let beside = self.folder.join("here.tmp");
        let mut file = private().open(&beside)?;
        file.write_all(serde_json::to_string_pretty(&*kept)?.as_bytes())?;
        file.sync_all()?;
        fs::rename(&beside, self.folder.join("here.json")).context("what is installed here could not be kept")
    }

    /// Everything the programs say goes there, but for the one-time link.
    fn log(&self) -> anyhow::Result<File> {
        fs::create_dir_all(&self.folder)?;
        Ok(OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.folder.join("here.log"))?)
    }

    fn installed(&self) -> bool {
        matches!(held(&self.kept).stage, Stage::Installed { .. })
    }

    fn at(&self, base: &Url) -> bool {
        self.installed() && ours(base, held(&self.kept).port)
    }

    fn is(&self, base: &Url, now: &Now) -> bool {
        self.at(base) && *held(&self.now) == *now
    }
}

/// What a person reads for a Bragnan: the one of this computer has a name, and any other its address.
pub fn name(app: &AppHandle, url: &str) -> String {
    if own(app, url) {
        text("here.yours")
    } else {
        host(url)
    }
}

/// Whether this is the address of the Bragnan of this computer.
pub fn own(app: &AppHandle, url: &str) -> bool {
    Url::parse(url).is_ok_and(|base| app.state::<Here>().at(&base))
}

/// The title of its window.
pub fn title(app: &AppHandle, base: &Url) -> String {
    if app.state::<Here>().at(base) {
        "Bragnan".to_owned()
    } else {
        format!("Bragnan, {}", host(base.as_str()))
    }
}

/// Whether there is a Bragnan here that this app is not connected to, which it can propose without asking for an address.
pub fn apart(app: &AppHandle) -> bool {
    let sessions = app.state::<Desk>().sessions();
    app.state::<Here>().installed() && !sessions.iter().any(|s| own(app, &s.url))
}

/// By its name: a browser keeps no passkey for a number.
fn address(port: u16) -> String {
    format!("http://localhost:{port}")
}

/// Whether this is the address of the Bragnan of this computer: a person may have connected it by its number.
fn ours(url: &Url, port: u16) -> bool {
    url.scheme() == "http"
        && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        && url.port_or_known_default() == Some(port)
}

/// Opens a page in the browser. When there is none, the page is shown, for the person to open it.
fn browse(app: &AppHandle, page: String) -> Result<(), Trouble> {
    let opened = open::that_detached(&page).is_ok();
    *held(&app.state::<Here>().page) = (!opened).then_some(page);
    if opened { Ok(()) } else { Err("browser") }
}

fn set(app: &AppHandle, now: Now) {
    *held(&app.state::<Here>().now) = now;
    window::changed(app);
    tray::refresh(app);
}

/// Whether the system was not given the person's agreement: Windows says it itself, `pkexec` with a code for a window that
/// is closed and another for a refusal, which depends on the desktop.
fn declined(system: System, code: Option<i32>) -> bool {
    match system {
        System::Linux => matches!(code, Some(126 | 127)),
        _ => code == Some(126),
    }
}

/// The last words of a program that only complained, from where it began in the log.
fn complaint(log: &Path, begins: u64) -> Option<String> {
    let mut file = File::open(log).ok()?;
    file.seek(SeekFrom::Start(begins)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.contains("#token="))
        .map(str::to_owned)
}

fn is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// The first port that nothing uses here: the Linux of Windows and of a Mac does not see what runs beside it.
fn free_port() -> u16 {
    (PORT..PORT + 100).find(|port| is_free(*port)).unwrap_or(PORT)
}

/// What the page names, in order.
fn parts(system: System, choices: Choices) -> Vec<&'static str> {
    let mut all = match system {
        System::Windows => vec!["system", "linux"],
        System::Mac => vec!["linux"],
        System::Linux => vec![],
    };
    all.extend(["docker", "settings", "options", "download", "start"]);
    if choices.voice {
        all.push("voice");
    }
    all
}

/// A program that shows no window of its own on Windows.
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut, reason = "only Windows changes it")]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// One installation, or one change of it, followed by the page.
struct Job {
    app: AppHandle,
    parts: Vec<&'static str>,
    /// The last lines of the last program, for what its words tell apart.
    last: Mutex<String>,
}

impl Job {
    fn new(app: &AppHandle, choices: Choices) -> Self {
        Self {
            app: app.clone(),
            parts: parts(SYSTEM, choices),
            last: Mutex::default(),
        }
    }

    fn part(&self, part: &str) {
        if self.parts.contains(&part) {
            let parts = self.parts.clone();
            let part = part.to_owned();
            set(&self.app, Now::Installing { part, parts });
        }
    }

    /// Runs a program to its end, what it says in the log. What it reads is given first.
    fn run(&self, mut command: Command, reads: Option<&[u8]>) -> Result<(), Stop> {
        let mut log = self.app.state::<Here>().log()?;
        writeln!(log, "\n$ {command:?}").ok();
        let begins = log.metadata().map_or(0, |m| m.len());
        command
            .stdin(if reads.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(log.try_clone().map_err(anyhow::Error::from)?);
        let mut child = command.spawn().map_err(|e| Stop {
            why: "here",
            said: Some(format!("{}: {e}", command.get_program().to_string_lossy())),
        })?;
        if let (Some(mut input), Some(bytes)) = (child.stdin.take(), reads) {
            // It ended before it read: how it ended says why.
            input.write_all(bytes).ok();
        }
        let mut last: VecDeque<String> = VecDeque::new();
        let mut stopped = None;
        let mut problem = None;
        if let Some(out) = child.stdout.take() {
            let mut out = BufReader::new(out);
            let mut bytes = Vec::new();
            while out.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
                let text = String::from_utf8_lossy(&bytes).replace('\0', "");
                let text = text.trim_end();
                match installer::read(text) {
                    Line::Part(part) => self.part(part),
                    Line::Link(link) if link.starts_with(TAILSCALE) => {
                        if let Err(code) = browse(&self.app, link.to_owned()) {
                            window::trouble(&self.app, code);
                        }
                    }
                    Line::Address(address) => {
                        let outside = address.starts_with("https://").then(|| address.to_owned());
                        self.app.state::<Here>().keep(|k| k.outside = outside)?;
                    }
                    Line::Link(link) => {
                        *held(&self.app.state::<Here>().link) = Some((link.to_owned(), Instant::now()));
                    }
                    Line::Problem(why) => problem = Some(why.to_owned()),
                    Line::Stopped(why) => stopped = Some(why.to_owned()),
                    Line::Other => {}
                }
                if !text.contains("#token=") {
                    writeln!(log, "{text}").ok();
                    if !text.trim().is_empty() {
                        last.push_back(text.to_owned());
                        if last.len() > 40 {
                            last.pop_front();
                        }
                    }
                }
                bytes.clear();
            }
        }
        let ended = child.wait().map_err(anyhow::Error::from)?;
        *held(&self.last) = last.make_contiguous().join("\n");
        if ended.success() {
            return Ok(());
        }
        if declined(SYSTEM, ended.code()) {
            // What the system says of it ("This incident has been reported.") would only worry who said no.
            return Err("here_declined".into());
        }
        Err(Stop {
            why: "here",
            // The problem says more than the "1 problem above" that ends it.
            said: problem
                .or(stopped)
                .or_else(|| last.pop_back())
                .or_else(|| complaint(&self.app.state::<Here>().folder.join("here.log"), begins)),
        })
    }

    fn tail(&self) -> String {
        held(&self.last).clone()
    }

    /// What a program answers, whether it worked, for what is only looked at.
    fn ask(&self, mut command: Command) -> (bool, String) {
        match command.stdin(Stdio::null()).output() {
            Ok(out) => {
                let mut said = String::from_utf8_lossy(&out.stdout).into_owned();
                said.push_str(&String::from_utf8_lossy(&out.stderr));
                (out.status.success(), said.replace('\0', ""))
            }
            Err(_) => (false, String::new()),
        }
    }

    /// Makes the Linux ready, which this system may have already.
    fn prepare(&self, port: u16, room: u64) -> Result<Next, Stop> {
        match SYSTEM {
            System::Windows => windows::prepare(self, room),
            System::Mac => mac::prepare(self, port, room),
            System::Linux => linux::prepare().map(|()| Next::Go),
        }
    }

    /// The installer that this app carries, as the administrator of that Linux.
    fn install(&self, args: &[String]) -> Result<(), Stop> {
        let script = installer::filled();
        match SYSTEM {
            System::Linux => self.run(linux::with_script(args), Some(script.as_bytes())),
            _ => {
                const FILE: &str = "/root/bragnan-install.sh";
                self.run(self.inside(&["tee", FILE]), Some(script.as_bytes()))?;
                let all: Vec<&str> = ["bash", FILE]
                    .into_iter()
                    .chain(args.iter().map(String::as_str))
                    .collect();
                self.run(self.inside(&all), None)
            }
        }
    }

    /// The installer that is beside Bragnan, which knows its version.
    fn manage(&self, args: &[&str]) -> Result<(), Stop> {
        let script = format!("{FOLDER}/install.sh");
        let all: Vec<&str> = ["bash", script.as_str()]
            .into_iter()
            .chain(args.iter().copied())
            .collect();
        self.run(self.inside(&all), None)
    }

    /// A program, as the administrator of the Linux Bragnan is in.
    fn inside(&self, args: &[&str]) -> Command {
        match SYSTEM {
            System::Windows => windows::inside(args),
            System::Mac => mac::inside(args),
            System::Linux => linux::inside(args),
        }
    }
}

/// The second this computer started, 0 when it does not say.
fn started() -> u64 {
    sysinfo::System::boot_time().unwrap_or(0)
}

/// Whether this computer started again since `then`. One that does not say when it started counts as
/// started again: the installation looks by itself at what is missing, and would wait for ever otherwise.
fn started_again(then: u64, now: u64) -> bool {
    // The clock of a computer moves a little: the same start is not a restart.
    now == 0 || now > then + 30
}

/// The memory of this computer in GB, when it says it.
fn memory() -> Option<u64> {
    let mut system = sysinfo::System::new().ok()?;
    system.refresh_memory();
    Some(system.total_memory().div_ceil(GB))
}

/// The space free where Bragnan would be, in GB, when this computer says it.
fn free(place: &Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
    let disk = disks
        .iter()
        .filter(|d| place.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())?;
    Some(disk.available_space() / GB)
}

fn home_folder() -> std::path::PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// The most the disk of its Linux may take, in GB. It grows with what it holds, and says that all of this is free: told
/// more than there is, Bragnan would not see the disk of the computer fill up. The computer keeps a tenth.
fn room(free_gb: Option<u64>) -> u64 {
    free_gb.map_or(60, |gb| gb.saturating_sub((gb / 10).max(5)).max(LEAST_FREE))
}

fn needs(own: bool) -> Needs {
    let home = home_folder();
    let place = if SYSTEM == System::Linux {
        Path::new("/var/lib")
    } else {
        &home
    };
    enough(SYSTEM, memory(), free(place), there_already() && !own)
}

/// One that this app did not install is left alone.
fn there_already() -> bool {
    SYSTEM == System::Linux && Path::new(FOLDER).exists()
}

fn enough(system: System, memory_gb: Option<u64>, free_gb: Option<u64>, already: bool) -> Needs {
    const MEMORY: u64 = 8;
    // Half of it goes to the Linux of Windows and of a Mac.
    let least = if system == System::Linux { 2 } else { 4 };
    Needs {
        memory_gb,
        free_gb,
        least_free_gb: LEAST_FREE,
        good_memory_gb: MEMORY,
        little_memory: memory_gb.is_some_and(|gb| gb < MEMORY),
        why_not: if already {
            Some("here_already")
        } else if memory_gb.is_some_and(|gb| gb < least) {
            Some("here_memory")
        } else if free_gb.is_some_and(|gb| gb < LEAST_FREE) {
            Some("here_disk")
        } else {
            None
        },
    }
}

#[tauri::command]
pub async fn here_needs(app: AppHandle) -> Result<Needs, Trouble> {
    let own = held(&app.state::<Here>().kept).own();
    tauri::async_runtime::spawn_blocking(move || needs(own))
        .await
        .map_err(|_| "unknown")
}

/// Runs `work` away from the window, one at a time, and shows what came of it.
fn does(app: &AppHandle, work: impl FnOnce(&AppHandle) -> Result<Now, Stop> + Send + 'static) {
    if app.state::<Here>().busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let now = work(&app).unwrap_or_else(Now::Failed);
        app.state::<Here>().busy.store(false, Ordering::SeqCst);
        let account = now == Now::Account;
        set(&app, now);
        if account {
            account_asked(&app);
        }
    });
}

/// Installs it with what the person ticked, or goes on where it stopped with what they had ticked.
#[tauri::command]
pub fn here_install(app: AppHandle, choices: Option<Choices>) -> Result<(), Trouble> {
    let here = app.state::<Here>();
    if here.installed() {
        return Err("unknown");
    }
    here.keep(|k| {
        if let Some(choices) = choices {
            k.choices = choices;
        }
        // Of one that was removed, another program may have taken the port since.
        if k.port == 0 || (k.stage == Stage::None && !is_free(k.port)) {
            k.port = free_port();
        }
        if k.room == 0 {
            k.room = room(free(&home_folder()));
        }
        k.stage = Stage::Begun;
    })
    .map_err(|_| "unknown")?;
    // Windows may have to restart in the middle, and Bragnan is on while the app is.
    app.autolaunch().enable().ok();
    install(&app);
    Ok(())
}

fn install(app: &AppHandle) {
    let kept = held(&app.state::<Here>().kept).clone();
    let job = Job::new(app, kept.choices);
    let first = job.parts[0];
    job.part(first);
    does(app, move |app| {
        let here = app.state::<Here>();
        if job.prepare(kept.port, kept.room)? == Next::Restart {
            here.keep(|k| k.stage = Stage::Restart { started: started() })?;
            return Ok(Now::Restart);
        }
        job.install(&installer::args(kept.choices, kept.port))?;
        if kept.choices.voice {
            job.part("voice");
            // Bragnan runs without it: it is added later in Administration, Server.
            job.manage(&["component", "add", "voice", "--yes"]).ok();
        }
        here.keep(|k| k.stage = Stage::Installed { account: false })?;
        hold(app);
        Ok(Now::Account)
    });
}

/// The person restarts the computer now: the app goes on by itself after that.
#[tauri::command]
pub fn here_restart(app: AppHandle) -> Result<(), Trouble> {
    if *held(&app.state::<Here>().now) != Now::Restart {
        return Err("unknown");
    }
    windows::restart().map_err(|_| "here_restart")
}

/// Forgets an installation that did not end. What it had begun stays for the next try.
#[tauri::command]
pub fn here_later(app: AppHandle) {
    let here = app.state::<Here>();
    if !here.busy.load(Ordering::SeqCst) && !here.installed() {
        set(&app, Now::None);
    }
}

/// Opens the page where the first account is made, once its link is known.
#[tauri::command]
pub async fn here_account(app: AppHandle) -> Result<(), Trouble> {
    let link = held(&app.state::<Here>().link).clone();
    let link = match link {
        Some((link, at)) if at.elapsed() < LINK_HOLDS => link,
        _ => {
            let job = Job::new(&app, Choices::default());
            tauri::async_runtime::spawn_blocking(move || job.manage(&["setup-link", "--yes", "--progress"]))
                .await
                .map_err(|_| "unknown")?
                .map_err(|e| e.why)?;
            let link = held(&app.state::<Here>().link).clone();
            link.ok_or("unknown")?.0
        }
    };
    // Nothing else than the page of this Bragnan is ever opened from what a program said.
    let ours = link.starts_with(&format!(
        "{}/setup#token=",
        address(held(&app.state::<Here>().kept).port)
    ));
    if !ours {
        return Err("unknown");
    }
    browse(&app, link)
}

/// The account is asked for in the browser. Once it is made, this computer is connected. One that was installed again on what
/// it held has its accounts: nothing is asked then.
fn account_asked(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        window::home(&app).ok();
        let (begun, mut asked) = (Instant::now(), false);
        while begun.elapsed() < LOOKS_UNTIL {
            if *held(&app.state::<Here>().now) != Now::Account {
                return;
            }
            match has_account(&app).await {
                Some(true) => {
                    app.state::<Here>()
                        .keep(|k| k.stage = Stage::Installed { account: true })
                        .ok();
                    set(&app, Now::Running);
                    let port = held(&app.state::<Here>().kept).port;
                    if let Err(code) = home::connect(app.clone(), address(port)).await {
                        window::trouble(&app, code);
                    }
                    return;
                }
                Some(false) if !asked => {
                    asked = true;
                    if let Err(code) = here_account(app.clone()).await {
                        window::trouble(&app, code);
                    }
                }
                _ => {}
            }
            tokio::time::sleep(LOOKS).await;
        }
    });
}

/// Whether somebody has an account there; nothing when it does not answer.
async fn has_account(app: &AppHandle) -> Option<bool> {
    #[derive(Deserialize)]
    struct Status {
        initialized: bool,
    }
    let port = held(&app.state::<Here>().kept).port;
    let asked = app
        .state::<Desk>()
        .http
        .get(format!("{}/api/v1/setup/status", address(port)))
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?;
    let text = asked.error_for_status().ok()?.text().await.ok()?;
    Some(serde_json::from_str::<Status>(&text).ok()?.initialized)
}

/// With the app: what was waiting for a restart goes on, and a Bragnan that is here is put on.
pub fn wake(app: &AppHandle) {
    let stage = held(&app.state::<Here>().kept).stage.clone();
    match stage {
        Stage::Restart { started: then } if started_again(then, started()) => {
            window::home(app).ok();
            app.state::<Here>().keep(|k| k.stage = Stage::Begun).ok();
            install(app);
        }
        Stage::Installed { .. } => start(app),
        _ => {}
    }
}

/// Puts Bragnan on, and says when it answers.
fn start(app: &AppHandle) {
    set(app, Now::Starting);
    let here = app.clone();
    if SYSTEM == System::Mac {
        std::thread::spawn(move || {
            mac::start().ok();
        });
    }
    hold(app);
    tauri::async_runtime::spawn(async move {
        let begun = Instant::now();
        while begun.elapsed() < ANSWERS_WITHIN {
            match has_account(&here).await {
                Some(true) => {
                    here.state::<Here>()
                        .keep(|k| k.stage = Stage::Installed { account: true })
                        .ok();
                    return set(&here, Now::Running);
                }
                Some(false) => return set(&here, Now::Account),
                None => tokio::time::sleep(LOOKS).await,
            }
            if *held(&here.state::<Here>().now) != Now::Starting {
                return;
            }
        }
        set(&here, Now::Stopped);
    });
}

/// For who prefers their browser to the window of the app.
#[tauri::command]
pub fn here_open(app: AppHandle) -> Result<(), Trouble> {
    let here = app.state::<Here>();
    if *held(&here.now) != Now::Running {
        return Err("unknown");
    }
    let page = address(held(&here.kept).port);
    browse(&app, page)
}

#[tauri::command]
pub fn here_start(app: AppHandle) {
    if app.state::<Here>().installed() {
        start(&app);
    }
}

/// Somebody opens it: one that is off is put on.
pub fn wanted(app: &AppHandle, base: &Url) {
    if off(app, base) {
        start(app);
    }
}

pub fn starting(app: &AppHandle, base: &Url) -> bool {
    app.state::<Here>().is(base, &Now::Starting)
}

pub fn off(app: &AppHandle, base: &Url) -> bool {
    app.state::<Here>().is(base, &Now::Stopped)
}

/// The Bragnan of this computer starts with the app, and answers a moment later: what opens it waits until it
/// does, or until `start` gives up, as long as somebody still wants it. Any other one is not waited for.
pub async fn awaited(app: &AppHandle, base: &Url, still: impl Fn() -> bool) {
    while starting(app, base) && still() {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Windows stops a Linux that no program uses: one that does nothing is kept there, as long as the app runs.
fn hold(app: &AppHandle) {
    if SYSTEM != System::Windows {
        return;
    }
    let here = app.state::<Here>();
    let (leaving, holder) = (here.leaving.clone(), here.holder.clone());
    if held(&holder).is_some() {
        return;
    }
    leaving.store(false, Ordering::SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        let here = app.state::<Here>();
        let (had, now) = (held(&here.kept).room, room(free(&home_folder())));
        // Before anything runs there, the only time it can grow.
        if had > 0 && now > had + had / 4 && windows::resize(now) {
            here.keep(|k| k.room = now).ok();
        }
        let mut tries = 0;
        while !leaving.load(Ordering::SeqCst) {
            let since = Instant::now();
            let child = windows::inside(&["sleep", "infinity"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(child) = child {
                *held(&holder) = Some(child);
                // Looked at, not waited for: who stops it takes it from here.
                while held(&holder)
                    .as_mut()
                    .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
                {
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            if since.elapsed() > HELD {
                tries = 0;
            }
            let Some(wait) = HELD_AGAIN.get(tries) else {
                break;
            };
            tries += 1;
            if !leaving.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_secs(*wait));
            }
        }
        held(&holder).take();
        if !leaving.load(Ordering::SeqCst) {
            set(&app, Now::Stopped);
        }
    });
}

/// What the menu of the icon says of it: the path of a text.
pub fn says(app: &AppHandle) -> Option<&'static str> {
    match *held(&app.state::<Here>().now) {
        Now::Installing { .. } => Some("here.tray.installing"),
        Now::Starting => Some("here.tray.starting"),
        Now::Running | Now::Account | Now::Copying | Now::Opening => Some("here.tray.running"),
        Now::Stopped => Some("here.tray.stopped"),
        Now::None | Now::Restart | Now::Failed(_) | Now::Removing => None,
    }
}

/// Closing the window does not stop what the app keeps on, nor what it is doing.
pub fn needs_app(app: &AppHandle) -> bool {
    stops_with_app(app) || app.state::<Here>().busy.load(Ordering::SeqCst)
}

/// Whether Bragnan stops with the app: where it is in a Linux that the app keeps on.
pub fn stops_with_app(app: &AppHandle) -> bool {
    SYSTEM != System::Linux && app.state::<Here>().installed()
}

/// Stops it as a computer is turned off: the database writes its last word.
pub fn stop(app: &AppHandle) {
    app.state::<Here>().leaving.store(true, Ordering::SeqCst);
    let mut command = match SYSTEM {
        System::Windows => windows::inside(&["systemctl", "poweroff"]),
        System::Mac => mac::stop(),
        System::Linux => return,
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.status().ok();
    if let Some(mut child) = held(&app.state::<Here>().holder).take() {
        child.kill().ok();
        child.wait().ok();
    }
}

/// Writes everything it holds, its key included, in one file among the person's documents.
#[tauri::command]
pub fn here_copy(app: AppHandle) -> Result<(), Trouble> {
    if !app.state::<Here>().installed() {
        return Err("unknown");
    }
    let documents = app.path().document_dir().map_err(|_| "here_copy")?;
    let before = held(&app.state::<Here>().now).clone();
    set(&app, Now::Copying);
    does(&app, move |app| {
        let done = copy(app, &documents);
        match done {
            Ok(file) => *held(&app.state::<Here>().copy) = Some(file),
            Err(code) => window::trouble(app, code),
        }
        Ok(before)
    });
    Ok(())
}

fn copy(app: &AppHandle, documents: &Path) -> Result<PathBuf, Trouble> {
    let job = Job::new(app, Choices::default());
    let day = time::OffsetDateTime::now_utc().date();
    let file = (1..100)
        .map(|n| match n {
            1 => documents.join(format!("bragnan-copy-{day}.tar")),
            n => documents.join(format!("bragnan-copy-{day}-{n}.tar")),
        })
        .find(|file| !file.exists())
        .ok_or("here_copy")?;
    fs::create_dir_all(documents).map_err(|_| "here_copy")?;
    let write = || private().create_new(true).open(&file).map_err(|_| "here_copy");
    let done = if SYSTEM == System::Linux {
        // One question of the system for both.
        linux::copy().stdin(Stdio::null()).stdout(write()?).status()
    } else {
        job.manage(&["backup", "--yes"]).map_err(|_| "here_copy")?;
        let (_, all) = job.ask(job.inside(&["ls", "-t", &format!("{FOLDER}/backups")]));
        let last = installer::last_backup(&all).ok_or("here_copy")?;
        let last = format!("backups/{last}");
        let sum = format!("{last}.sha256");
        job.inside(&["tar", "-C", FOLDER, "-cf", "-", &last, &sum, "secrets/master.key"])
            .stdin(Stdio::null())
            .stdout(write()?)
            .status()
    };
    if done.is_ok_and(|s| s.success()) {
        return Ok(file);
    }
    fs::remove_file(&file).ok();
    Err("here_copy")
}

/// Gives it an address that the person's own devices reach, through Tailscale, or takes it back.
#[tauri::command]
pub fn here_phone(app: AppHandle, on: bool) -> Result<(), Trouble> {
    if *held(&app.state::<Here>().now) != Now::Running {
        return Err("unknown");
    }
    set(&app, Now::Opening);
    does(&app, move |app| {
        let job = Job::new(app, Choices::default());
        let way = if on { "tailscale" } else { "off" };
        if let Err(stop) = job.manage(&["way-in", way, "--yes", "--progress"]) {
            *held(&app.state::<Here>().trouble) = stop.said;
            window::trouble(app, "here_phone");
        } else if !on {
            app.state::<Here>().keep(|k| k.outside = None)?;
        }
        Ok(Now::Running)
    });
    Ok(())
}

/// Takes it off this computer. On Windows and on a Mac its Linux goes with all it holds; on Linux, the data stays where
/// the installer says, which never deletes any.
#[tauri::command]
pub fn here_remove(app: AppHandle) -> Result<(), Trouble> {
    let here = app.state::<Here>();
    if held(&here.kept).stage == Stage::None {
        return Err("unknown");
    }
    set(&app, Now::Removing);
    does(&app, |app| {
        let here = app.state::<Here>();
        let job = Job::new(app, Choices::default());
        here.leaving.store(true, Ordering::SeqCst);
        if let Some(mut child) = held(&here.holder).take() {
            child.kill().ok();
            child.wait().ok();
        }
        match SYSTEM {
            System::Windows => windows::remove(&job)?,
            System::Mac => mac::remove(&job)?,
            System::Linux => {
                if there_already() {
                    job.manage(&["uninstall", "--yes"])?;
                }
            }
        }
        let port = held(&here.kept).port;
        here.keep(|k| *k = k.removed(SYSTEM))?;
        *held(&here.link) = None;
        // It cannot be told: it is not there any more.
        for session in app.state::<Desk>().sessions() {
            if Url::parse(&session.url).is_ok_and(|url| ours(&url, port)) {
                window::leave(app, &session.instance_id);
            }
        }
        Ok(Now::None)
    });
    Ok(())
}

/// The folder of the log, for the page that shows what stopped.
#[tauri::command]
pub fn here_log(app: AppHandle) -> Result<(), Trouble> {
    let here = app.state::<Here>();
    open::that_detached(here.folder.join("here.log")).map_err(|_| "unknown")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn texts() -> Value {
        serde_json::from_str(include_str!(
            "../../../../../packages/i18n/messages/desktop/en.json"
        ))
        .unwrap()
    }

    #[test]
    fn what_is_kept_says_where_to_go_on() {
        let folder = std::env::temp_dir().join(format!("bragnan-desktop-here-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        let here = Here::new(folder.clone());
        assert_eq!(*held(&here.now), Now::None);
        here.keep(|k| {
            k.stage = Stage::Restart { started: 7 };
            k.port = 3001;
            k.choices.voice = true;
        })
        .unwrap();
        let again = Here::new(folder.clone());
        assert_eq!(*held(&again.now), Now::Restart);
        assert_eq!(again.look().address, "http://localhost:3001");
        assert!(again.look().choices.voice);
        // Stopped in the middle: said, never started again by itself.
        again.keep(|k| k.stage = Stage::Begun).unwrap();
        assert!(matches!(*held(&Here::new(folder.clone()).now), Now::Failed(_)));
        fs::write(folder.join("here.json"), "{").unwrap();
        assert_eq!(*held(&Here::new(folder.clone()).kept), Kept::default());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn only_the_bragnan_of_this_computer_is_waited_for() {
        let folder = std::env::temp_dir().join(format!("bragnan-desktop-own-{}", std::process::id()));
        fs::remove_dir_all(&folder).ok();
        let url = |text: &str| Url::parse(text).unwrap();
        let here = Here::new(folder.clone());
        here.keep(|k| k.port = 3001).unwrap();
        assert!(
            !here.at(&url("http://localhost:3001")),
            "nothing is installed yet"
        );
        here.keep(|k| k.stage = Stage::Installed { account: true })
            .unwrap();
        // As the app finds it when it starts.
        let again = Here::new(folder.clone());
        assert!(again.is(&url("http://localhost:3001/"), &Now::Starting));
        assert!(again.is(&url("http://127.0.0.1:3001"), &Now::Starting));
        for other in [
            "http://localhost:3000",
            "https://localhost:3001",
            "https://bragnan.example",
        ] {
            assert!(!again.is(&url(other), &Now::Starting), "{other}");
        }
        *held(&again.now) = Now::Running;
        assert!(!again.is(&url("http://localhost:3001"), &Now::Starting));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn one_that_was_removed_can_come_back() {
        let kept = Kept {
            stage: Stage::Installed { account: true },
            port: 4246,
            outside: Some("https://a.example".to_owned()),
            ..Kept::default()
        };
        assert!(kept.own() && !Kept::default().own());
        let removed = kept.removed(System::Linux);
        assert!(removed.own(), "its data is still in /opt/bragnan");
        assert_eq!(
            (removed.port, removed.outside, removed.stage),
            (4246, None, Stage::None)
        );
        assert_eq!(kept.removed(System::Windows), Kept::default());
    }

    #[test]
    fn a_refusal_is_told_from_a_failure() {
        assert!(declined(System::Windows, Some(126)) && !declined(System::Windows, Some(127)));
        assert!(declined(System::Linux, Some(126)) && declined(System::Linux, Some(127)));
        assert!(!declined(System::Linux, Some(1)) && !declined(System::Linux, None));
    }

    #[test]
    fn a_program_that_only_complained_is_heard() {
        let log = std::env::temp_dir().join(format!("bragnan-desktop-log-{}", std::process::id()));
        fs::write(&log, "before\n$ it\nNo space left on device\n\n").unwrap();
        assert_eq!(complaint(&log, 12).as_deref(), Some("No space left on device"));
        assert_eq!(complaint(&log, 400), None);
        fs::remove_file(&log).unwrap();
    }

    #[test]
    fn a_small_computer_is_told_before() {
        let why = |system, memory, free| enough(system, Some(memory), Some(free), false).why_not;
        assert_eq!(why(System::Windows, 8, 50), None);
        assert_eq!(why(System::Windows, 3, 50), Some("here_memory"));
        assert_eq!(why(System::Linux, 3, 50), None);
        assert_eq!(why(System::Mac, 16, 5), Some("here_disk"));
        assert!(enough(System::Windows, Some(6), Some(50), false).little_memory);
        assert_eq!(
            enough(System::Linux, Some(16), Some(50), true).why_not,
            Some("here_already")
        );
        let unknown = enough(System::Windows, None, None, false);
        assert!(unknown.why_not.is_none() && !unknown.little_memory);
    }

    #[test]
    fn its_disk_never_says_more_than_the_computer_has() {
        assert_eq!(room(Some(500)), 450);
        assert_eq!(room(Some(40)), 35);
        assert_eq!(room(Some(16)), LEAST_FREE);
        assert_eq!(room(None), 60);
    }

    #[test]
    fn a_restart_is_told_from_the_same_start() {
        assert!(!started_again(1000, 1002));
        assert!(started_again(1000, 1200));
        assert!(started_again(1000, 0));
    }

    #[test]
    fn each_part_choice_and_trouble_has_its_text() {
        let texts = texts();
        let all = Choices {
            voice: true,
            ..Choices::default()
        };
        for system in [System::Windows, System::Mac, System::Linux] {
            for part in parts(system, all) {
                assert!(texts["here"]["parts"][part].is_string(), "{part}");
            }
        }
        for (choice, _) in serde_json::to_value(all).unwrap().as_object().unwrap() {
            assert!(texts["here"]["choices"][choice].is_string(), "{choice}");
            assert!(
                texts["here"]["choices"][format!("{choice}Help")].is_string(),
                "{choice}"
            );
        }
        for code in [
            "here",
            "here_already",
            "here_copy",
            "here_declined",
            "here_disk",
            "here_interrupted",
            "here_mac",
            "here_memory",
            "here_phone",
            "here_pkexec",
            "here_restart",
            "here_virtual",
            "here_windows",
            "here_wsl_old",
        ] {
            assert!(texts["errors"][code].is_string(), "{code}");
        }
    }
}
