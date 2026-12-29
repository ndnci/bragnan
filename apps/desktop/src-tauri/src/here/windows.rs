//! Windows: a Linux of its own in WSL 2, named `Bragnan`, beside those the person may have. It sees neither the disks nor
//! the programs of Windows.

use std::process::Command;

use super::{Job, Next, Stop, quiet};

const NAME: &str = "Bragnan";
const LINUX: &str = "Ubuntu-24.04";
/// The first that gives a Linux the name it is told.
const LEAST: [u32; 3] = [2, 4, 4];
/// Docker needs systemd; the rest closes the ways to Windows.
const SETTINGS: &str = "\
[boot]
systemd=true

[automount]
enabled=false

[interop]
enabled=false
appendWindowsPath=false

[user]
default=root
";

fn wsl(args: &[&str]) -> Command {
    let mut command = quiet("wsl.exe");
    // Without it, it writes in UTF-16.
    command.env("WSL_UTF8", "1").args(args);
    command
}

/// A program in that Linux, as its administrator. No shell reads it.
pub fn inside(args: &[&str]) -> Command {
    let mut command = wsl(&["-d", NAME, "-u", "root", "--cd", "/", "--exec"]);
    command.args(args);
    command
}

/// The first number of a text such as `WSL version: 2.6.1.0`, whose words are in the language of Windows.
fn version(said: &str) -> Option<[u32; 3]> {
    said.split(|c: char| !c.is_ascii_digit() && c != '.')
        .find_map(|word| {
            let mut numbers = word.split('.').map(str::parse);
            match (numbers.next(), numbers.next(), numbers.next()) {
                (Some(Ok(a)), Some(Ok(b)), Some(Ok(c))) => Some([a, b, c]),
                _ => None,
            }
        })
}

/// A part of Windows is off, or was just turned on.
fn needs_windows(said: &str) -> bool {
    [
        "WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED",
        "WSL_E_INSTALL_PROCESS_FAILED",
        "0x8007019e",
        "0x800701bc",
    ]
    .iter()
    .any(|code| said.contains(code))
}

/// The processor's virtualization is off, in the settings of the computer that come before Windows.
fn needs_processor(said: &str) -> bool {
    [
        "HCS_E_HYPERV_NOT_INSTALLED",
        "0x80370102",
        "HCS_E_SERVICE_NOT_AVAILABLE",
    ]
    .iter()
    .any(|code| said.contains(code))
}

/// Turns WSL on. Windows asks for the agreement of an administrator itself.
fn turn_on(job: &Job) -> Result<Next, Stop> {
    let mut command = quiet("powershell.exe");
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "try { $p = Start-Process wsl.exe -ArgumentList '--install','--no-distribution' -Verb RunAs -WindowStyle Hidden \
         -Wait -PassThru } catch { exit 126 }; exit $p.ExitCode",
    ]);
    job.run(command, None)?;
    Ok(Next::Restart)
}

pub fn prepare(job: &Job, room_gb: u64) -> Result<Next, Stop> {
    job.part("system");
    if quiet("wsl.exe").arg("--help").output().is_err() {
        return Err("here_windows".into());
    }
    let has = |job: &Job| version(&job.ask(wsl(&["--version"])).1);
    match has(job) {
        None => return turn_on(job),
        Some(old) if old < LEAST => {
            job.run(wsl(&["--update"]), None)?;
            if has(job).is_none_or(|v| v < LEAST) {
                return Err("here_wsl_old".into());
            }
        }
        Some(_) => {}
    }
    job.part("linux");
    if !is_there(job) {
        let size = format!("{room_gb}GB");
        let args = [
            "--install",
            "-d",
            LINUX,
            "--name",
            NAME,
            "--vhd-size",
            &size,
            "--no-launch",
        ];
        if let Err(stop) = job.run(wsl(&args), None) {
            let said = job.tail();
            if needs_processor(&said) {
                return Err("here_virtual".into());
            }
            if needs_windows(&said) {
                return turn_on(job);
            }
            return Err(stop);
        }
    }
    let (_, now) = job.ask(inside(&["cat", "/etc/wsl.conf"]));
    if now != SETTINGS {
        job.run(inside(&["tee", "/etc/wsl.conf"]), Some(SETTINGS.as_bytes()))?;
        // Read when it starts.
        job.run(wsl(&["--terminate", NAME]), None)?;
    }
    Ok(Next::Go)
}

/// Lets the disk of its Linux grow further; refused while it runs.
pub fn resize(room_gb: u64) -> bool {
    wsl(&["--manage", NAME, "--resize", &format!("{room_gb}GB")])
        .output()
        .is_ok_and(|out| out.status.success())
}

fn is_there(job: &Job) -> bool {
    named(&job.ask(wsl(&["--list", "--quiet"])).1)
}

fn named(list: &str) -> bool {
    list.lines().any(|line| line.trim() == NAME)
}

/// Its Linux and all it holds.
pub fn remove(job: &Job) -> Result<(), Stop> {
    if is_there(job) {
        job.run(wsl(&["--unregister", NAME]), None)?;
    }
    Ok(())
}

pub fn restart() -> std::io::Result<()> {
    quiet("shutdown.exe").args(["/r", "/t", "0"]).spawn().map(drop)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_in_any_language() {
        assert_eq!(
            version("WSL version: 2.6.1.0\nKernel version: 6.6.87.2-1\n"),
            Some([2, 6, 1])
        );
        assert_eq!(version("Version WSL\u{a0}: 2.4.4.0"), Some([2, 4, 4]));
        assert_eq!(version("Windows Subsystem for Linux is not installed."), None);
        assert!([2, 3, 26] < LEAST && [2, 10, 0] > LEAST);
    }

    #[test]
    fn only_its_own_linux_is_its_own() {
        assert!(named("Ubuntu\r\nBragnan\r\n"));
        assert!(!named("Bragnan-old\nUbuntu-24.04\n"));
    }

    #[test]
    fn what_windows_says_is_told_apart() {
        let off =
            "Error code: Wsl/InstallDistro/Service/RegisterDistro/CreateVm/HCS/HCS_E_HYPERV_NOT_INSTALLED";
        assert!(needs_processor(off) && !needs_windows(off));
        assert!(needs_windows("Wsl/WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED"));
    }
}
