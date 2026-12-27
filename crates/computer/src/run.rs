//! A program, without a shell: its path, its arguments, a folder, few variables, a limit of time and of
//! output.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::process::{Child, Command};

use crate::answer::{Ended, Failed, Output};
use crate::choose::is_program;
use crate::files;
use crate::reach::Reach;

pub const TIME: Duration = Duration::from_secs(300);
/// Of each of its two outputs.
pub const OUTPUT: usize = 200 * 1024;

/// What a program needs to find its way. Everything else stays here: many people keep keys in variables.
const VARIABLES: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "LANGUAGE",
    "TZ",
    "TMPDIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_RUNTIME_DIR",
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "DBUS_SESSION_BUS_ADDRESS",
    "SystemRoot",
    "windir",
    "SystemDrive",
    "USERPROFILE",
    "USERNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "ProgramFiles(x86)",
    "TEMP",
    "TMP",
    "PATHEXT",
];

pub async fn run(
    reach: &Reach,
    program: &Path,
    args: &[String],
    folder: &Path,
    time: Duration,
    stopped: impl Future,
) -> Result<Output, Failed> {
    if !reach.rights.programs.iter().any(|p| p.path == program) {
        return Err(Failed::NotAllowed);
    }
    if !is_program(program) {
        return Err(Failed::Missing);
    }
    let folder = files::start_in(reach, folder)?;
    let mut command = alone(program, &folder);
    command.args(args).stdin(Stdio::null());
    let mut child = command.spawn()?;
    let whole = Whole::of(&child)?;
    let out = tokio::spawn(kept(child.stdout.take()));
    let err = tokio::spawn(kept(child.stderr.take()));
    let ended = tokio::select! {
        done = child.wait() => done.map(|_| Ended::ByItself)?,
        () = tokio::time::sleep(time) => Ended::Time,
        _ = stopped => Ended::Stopped,
    };
    // Also what it left behind when it ended by itself: nothing goes on that nobody can stop.
    whole.end();
    child.start_kill().ok();
    let code = child.wait().await?.code().filter(|_| ended == Ended::ByItself);
    let ((out, cut), (err, cut_too)) = (finish(out).await, finish(err).await);
    Ok(Output {
        code,
        out,
        err,
        cut: cut || cut_too,
        ended,
    })
}

/// A program to start in `folder`, with few variables and in a group of its own.
pub(crate) fn alone(program: &Path, folder: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .current_dir(folder)
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| {
            name.to_str()
                .is_some_and(|n| VARIABLES.contains(&n) || n.starts_with("LC_"))
        }))
        // A folder made to look like a repository gives git no commands of its own.
        .envs([
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "safe.bareRepository"),
            ("GIT_CONFIG_VALUE_0", "explicit"),
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // Its own group, to stop what it starts with it.
    #[cfg(unix)]
    command.process_group(0);
    command
}

/// Reads all of it, so that the program does not wait, and keeps the beginning.
async fn kept(from: Option<impl AsyncRead + Unpin>) -> (Vec<u8>, bool) {
    let (mut kept, mut cut, mut part) = (Vec::new(), false, [0_u8; 8192]);
    let Some(mut from) = from else {
        return (kept, cut);
    };
    while let Ok(n @ 1..) = from.read(&mut part).await {
        let room = OUTPUT - kept.len();
        kept.extend_from_slice(&part[..n.min(room)]);
        cut |= n > room;
    }
    (kept, cut)
}

/// Something it left behind may hold its output open: that is not waited for.
async fn finish(reading: tokio::task::JoinHandle<(Vec<u8>, bool)>) -> (String, bool) {
    let stop = reading.abort_handle();
    match tokio::time::timeout(Duration::from_secs(2), reading).await {
        Ok(Ok((bytes, cut))) => (String::from_utf8_lossy(&bytes).into_owned(), cut),
        _ => {
            stop.abort();
            (String::new(), true)
        }
    }
}

/// A program and all that it starts. On Linux and macOS, one that leaves its group on purpose is not in it.
#[cfg(unix)]
pub(crate) struct Whole(Option<rustix::process::Pid>);

#[cfg(unix)]
impl Whole {
    #[allow(clippy::unnecessary_wraps)]
    pub(crate) fn of(child: &Child) -> std::io::Result<Self> {
        let id = child.id().map(u32::cast_signed);
        Ok(Self(id.and_then(rustix::process::Pid::from_raw)))
    }

    pub(crate) fn end(self) {
        drop(self);
    }
}

/// The call may be dropped: all of it ends then too.
#[cfg(unix)]
impl Drop for Whole {
    fn drop(&mut self) {
        if let Some(group) = self.0.take() {
            rustix::process::kill_process_group(group, rustix::process::Signal::KILL).ok();
        }
    }
}

#[cfg(windows)]
pub(crate) struct Whole(win32job::Job);

#[cfg(windows)]
impl Whole {
    pub(crate) fn of(child: &Child) -> std::io::Result<Self> {
        let job = (|| {
            let mut limits = win32job::ExtendedLimitInfo::new();
            // Closed, it ends all that is in it.
            limits.limit_kill_on_job_close();
            let job = win32job::Job::create_with_limit_info(&limits)?;
            if let Some(handle) = child.raw_handle() {
                job.assign_process(handle as isize)?;
            }
            Ok(job)
        })();
        job.map(Self)
            .map_err(|e: win32job::JobError| std::io::Error::other(e.to_string()))
    }

    pub(crate) fn end(self) {
        drop(self.0);
    }
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::Instant;

    use super::*;
    use tokio::sync::watch;

    async fn on(mut stopped: watch::Receiver<bool>) {
        stopped.wait_for(|s| *s).await.ok();
    }
    use crate::rights::{Ask, Rights};

    fn setup(what: &str) -> (PathBuf, Reach) {
        let root = crate::tests::folder(what).canonicalize().unwrap();
        let mut rights = Rights::default();
        rights.allow_folder(&root, true, Ask::App).unwrap();
        // The person allows a shell here to have programs of every kind in the tests.
        for p in ["/bin/sh", "/bin/echo"] {
            rights.allow_program(Path::new(p), Ask::App).unwrap();
        }
        let reach = Reach::on(rights, &root.join("bragnan/computer"), None, vec![]);
        (root, reach)
    }

    async fn sh(rights: &Reach, folder: &Path, script: &str, time: u64) -> Output {
        let (_go, stopped) = watch::channel(false);
        let args = ["-c".to_owned(), script.to_owned()];
        run(
            rights,
            Path::new("/bin/sh"),
            &args,
            folder,
            Duration::from_millis(time),
            on(stopped),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn arguments_are_never_read_by_a_shell() {
        let (root, rights) = setup("args");
        let (_go, stopped) = watch::channel(false);
        let args = ["$(id); `id` && id".to_owned(), "*".to_owned()];
        let done = run(&rights, Path::new("/bin/echo"), &args, &root, TIME, on(stopped))
            .await
            .unwrap();
        assert_eq!((done.code, done.out.as_str()), (Some(0), "$(id); `id` && id *\n"));
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn only_a_program_of_the_list_in_an_allowed_folder() {
        let (root, rights) = setup("list");
        let (_go, stopped) = watch::channel(false);
        for (program, folder) in [
            ("/bin/ls", root.as_path()),
            ("sh", &root),
            ("/bin/../bin/sh", &root),
            ("/bin/sh", Path::new("/")),
        ] {
            let done = run(
                &rights,
                Path::new(program),
                &[],
                folder,
                TIME,
                on(stopped.clone()),
            )
            .await;
            assert!(done.is_err(), "{program} in {}", folder.display());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn the_variables_of_the_person_stay_here() {
        let (root, rights) = setup("vars");
        let seen = sh(&rights, &root, "env", 5000).await.out;
        for line in seen.lines() {
            let name = line.split('=').next().unwrap_or_default();
            // The shell makes these by itself, and those of git are ours.
            let own = ["PWD", "OLDPWD", "SHLVL", "_"].contains(&name) || name.starts_with("GIT_CONFIG_");
            assert!(
                own || VARIABLES.contains(&name) || name.starts_with("LC_"),
                "{name}"
            );
        }
        assert!(
            std::env::vars().any(|(n, _)| n.starts_with("CARGO")),
            "there was something to hide"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn it_ends_with_all_it_started() {
        let (root, rights) = setup("ends");
        let start = Instant::now();
        let done = sh(&rights, &root, "(sleep 3; echo late > late) & sleep 30", 300).await;
        assert_eq!((done.ended, done.code), (Ended::Time, None));
        assert!(start.elapsed() < Duration::from_secs(3));
        tokio::time::sleep(Duration::from_millis(3200)).await;
        assert!(!root.join("late").exists(), "a program it started went on");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn what_it_leaves_behind_ends_with_it() {
        let (root, rights) = setup("behind");
        let done = sh(
            &rights,
            &root,
            "(sleep 1; echo late > late) >/dev/null 2>&1 & exit 0",
            20_000,
        )
        .await;
        assert_eq!((done.ended, done.code), (Ended::ByItself, Some(0)));
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert!(!root.join("late").exists(), "a program it left behind went on");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn the_person_stops_everything() {
        let (root, rights) = setup("stop");
        let (go, stopped) = watch::channel(false);
        let args = ["-c".to_owned(), "sleep 30".to_owned()];
        let running = run(&rights, Path::new("/bin/sh"), &args, &root, TIME, on(stopped));
        let (done, ()) = tokio::join!(running, async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            go.send(true).unwrap();
        });
        assert_eq!(done.unwrap().ended, Ended::Stopped);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn an_endless_output_is_cut() {
        let (root, rights) = setup("cut");
        let done = sh(
            &rights,
            &root,
            "head -c 5000000 /dev/zero | tr '\\0' x; echo error >&2; exit 3",
            20_000,
        )
        .await;
        assert_eq!((done.out.len(), done.cut, done.code), (OUTPUT, true, Some(3)));
        assert_eq!(done.err, "error\n");
        fs::remove_dir_all(root).unwrap();
    }
}
