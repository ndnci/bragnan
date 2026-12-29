//! Linux: this very system, with the installer of a server. The system asks for the password itself, once for each thing.

use std::process::Command;

use super::{FOLDER, Stop};

/// Reads the installer into a file of the administrator, which nobody else can change, and runs it. 126 and 127 are
/// left to `pkexec`, for a refusal.
const WITH_SCRIPT: &str = r#"umask 077; f="$(mktemp)" && cat >"$f" && bash "$f" "$@" </dev/null; r=$?; rm -f "$f"; [ "$r" -lt 126 ] || r=1; exit "$r""#;

/// A backup, then the last one and the key of the vault, in one archive on its output.
const COPY: &str = r#"set -e; cd "$1"; bash ./install.sh backup --yes >&2; last="$(ls -t backups | grep -E '^bragnan-[A-Za-z0-9]+\.tar(\.age)?$' | head -n 1)"; exec tar -cf - "backups/$last" "backups/$last.sha256" secrets/master.key"#;

pub fn prepare() -> Result<(), Stop> {
    // Its own help: nothing is asked.
    match Command::new("pkexec").arg("--version").output() {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err("here_pkexec".into()),
    }
}

pub fn inside(args: &[&str]) -> Command {
    let mut command = Command::new("pkexec");
    command.args(args);
    command
}

pub fn with_script(args: &[String]) -> Command {
    let mut command = Command::new("pkexec");
    command.args(["sh", "-c", WITH_SCRIPT, "bragnan"]).args(args);
    command
}

pub fn copy() -> Command {
    inside(&["sh", "-c", COPY, "bragnan", FOLDER])
}

#[cfg(test)]
#[cfg(target_os = "linux")]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::Write as _;
    use std::process::Stdio;

    use super::*;

    #[test]
    fn the_script_is_read_whole_then_run_with_its_words() {
        let mut child = Command::new("sh")
            .args(["-c", WITH_SCRIPT, "bragnan", "install", "two words"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let script = "echo \"$1|$2|$(cat | wc -c)\"; exit 3\n";
        child.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "install|two words|0");
        assert_eq!(out.status.code(), Some(3));
    }

    #[test]
    fn a_copy_is_the_last_backup_and_the_key() {
        let folder = std::env::temp_dir().join(format!("bragnan-desktop-copy-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("secrets")).unwrap();
        std::fs::write(folder.join("secrets/master.key"), "k").unwrap();
        std::fs::write(
            folder.join("install.sh"),
            "mkdir -p backups; echo hello; echo b >backups/bragnan-20261229T000000Z.tar; echo s >backups/bragnan-20261229T000000Z.tar.sha256\n",
        )
        .unwrap();
        let out = Command::new("sh")
            .args(["-c", COPY, "bragnan"])
            .arg(&folder)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let mut tar = Command::new("tar")
            .arg("-t")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        tar.stdin.take().unwrap().write_all(&out.stdout).unwrap();
        let list = tar.wait_with_output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&list.stdout),
            "backups/bragnan-20261229T000000Z.tar\nbackups/bragnan-20261229T000000Z.tar.sha256\nsecrets/master.key\n"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
