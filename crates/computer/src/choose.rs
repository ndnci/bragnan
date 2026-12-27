//! Choosing the rights, on this computer, and keeping them.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::agents::{self, is_its_program};
use crate::reach::{real, sayable, secret};
use crate::rights::{Ask, CodingAgent, Folder, LONGEST, MOST, Program, Rights};

impl Rights {
    fn file(folder: &Path) -> PathBuf {
        folder.join("rights.json")
    }

    /// A file that cannot be read gives no right: never more than what the person chose.
    pub fn load(folder: &Path) -> Result<Self> {
        match fs::read_to_string(Self::file(folder)) {
            Ok(text) => serde_json::from_str::<Self>(&text)
                .context("the rights of this computer cannot be read")?
                .sound(),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).context("the rights of this computer cannot be read"),
        }
    }

    /// What could not have been chosen here was not: the whole file is refused.
    fn sound(self) -> Result<Self> {
        let folder = |p: &Path| p.is_absolute() && p.parent().is_some() && !secret(p) && sayable(p);
        let program = |p: &Path| p.is_absolute() && !own(p) && sayable(p);
        let agent = |a: &CodingAgent| {
            agents::known(&a.id).is_some_and(|known| {
                let named = a.path.file_stem();
                named.is_some_and(|stem| stem.eq_ignore_ascii_case(known.program))
            })
        };
        if !self.folders.iter().all(|f| folder(&f.path))
            || !self.programs.iter().all(|p| program(&p.path))
            || !self.agents.iter().all(|a| agent(a) && program(&a.path))
            // Of a browser, which keeps its own.
            || !self.sites.is_empty()
        {
            bail!("the rights of this computer hold something that cannot be allowed");
        }
        Ok(self)
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        crate::write_whole(
            &Self::file(folder),
            serde_json::to_string_pretty(self)?.as_bytes(),
        )
    }

    /// Lets Bragnan in a folder, or changes what it may do there.
    pub fn allow_folder(&mut self, path: &Path, write: bool, ask: Ask) -> Result<()> {
        let path = real(path).with_context(|| format!("{} is not here", path.display()))?;
        if !path.is_dir() {
            bail!("{} is not a folder", path.display());
        }
        if path.parent().is_none() {
            bail!("the whole computer cannot be allowed: choose a folder");
        }
        fits(&path, self.folders.len())?;
        if secret(&path) {
            bail!("{} holds keys or passwords: it cannot be allowed", path.display());
        }
        self.folders.retain(|f| f.path != path);
        self.folders.push(Folder { path, write, ask });
        self.folders.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(())
    }

    /// Lets Bragnan start a program. The path stays as it was given: a system replaces what a link leads
    /// to when it updates a program.
    pub fn allow_program(&mut self, path: &Path, ask: Ask) -> Result<()> {
        if !path.is_absolute() {
            bail!("{}: write the whole path of the program", path.display());
        }
        if !is_program(path) {
            bail!("{} is not a program", path.display());
        }
        fits(path, self.programs.len())?;
        if own(path) {
            bail!("Bragnan's own program chooses what is allowed here: it cannot be allowed itself");
        }
        self.programs.retain(|p| p.path != path);
        self.programs.push(Program {
            path: path.to_owned(),
            ask,
        });
        self.programs.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(())
    }

    /// Lets Bragnan give work to a coding agent of this computer, or changes how. Its program is `path`, or the one that
    /// is found.
    pub fn allow_agent(&mut self, id: &str, path: Option<&Path>, commands: bool, ask: Ask) -> Result<()> {
        let known = agents::known(id).with_context(|| {
            let all: Vec<&str> = agents::KNOWN.iter().map(|a| a.id).collect();
            format!("no coding agent is called that: {}", all.join(", "))
        })?;
        let path = match path {
            Some(path) => path.to_owned(),
            None => agents::find(known)
                .with_context(|| format!("{} is not here: `{}` was not found", known.name, known.program))?,
        };
        if !is_its_program(known, &path) || own(&path) {
            bail!(
                "{} is not the program of {}: `{}`",
                path.display(),
                known.name,
                known.program
            );
        }
        fits(&path, 0)?;
        self.agents.retain(|a| a.id != id);
        self.agents.push(CodingAgent {
            id: id.to_owned(),
            path,
            commands,
            ask,
        });
        self.agents.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(())
    }

    /// Takes a coding agent back. True when there was one.
    pub fn take_agent_back(&mut self, id: &str) -> bool {
        let before = self.agents.len();
        self.agents.retain(|a| a.id != id);
        before != self.agents.len()
    }

    /// Takes a folder or a program back. True when there was one.
    pub fn take_back(&mut self, path: &Path) -> bool {
        let before = self.folders.len() + self.programs.len();
        self.folders.retain(|f| f.path != path);
        self.programs.retain(|p| p.path != path);
        before != self.folders.len() + self.programs.len()
    }
}

/// What the instance takes when this computer says what it allows.
fn fits(path: &Path, already: usize) -> Result<()> {
    if already >= MOST {
        bail!("{MOST} are allowed already: take one back first");
    }
    if path.as_os_str().len() > LONGEST || !sayable(path) {
        bail!("this path is too long, or holds characters that cannot be shown");
    }
    Ok(())
}

/// Bragnan itself, whatever name leads to it.
fn own(path: &Path) -> bool {
    let named = |p: &Path| {
        p.file_stem()
            .is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("bragnan"))
    };
    let real = path.canonicalize().ok();
    named(path)
        || real.as_deref().is_some_and(named)
        || real.is_some() && real == std::env::current_exe().ok().and_then(|p| p.canonicalize().ok())
}

/// A program that is known to run whatever it is given: the person is told so before allowing it. No list is
/// whole, and any program reaches what its person reaches: that is said of each one.
pub fn runs_anything(path: &Path) -> bool {
    const THEM: &[&str] = &[
        "ansible",
        "ansible-playbook",
        "ash",
        "at",
        "awk",
        "bash",
        "batch",
        "bun",
        "busybox",
        "cargo",
        "cmd",
        "code",
        "codium",
        "crontab",
        "cscript",
        "csh",
        "dash",
        "deno",
        "doas",
        "docker",
        "emacs",
        "env",
        "expect",
        "find",
        "fish",
        "flatpak-spawn",
        "gawk",
        "gdb",
        "git",
        "go",
        "gradle",
        "java",
        "just",
        "ksh",
        "lua",
        "make",
        "mshta",
        "mvn",
        "nice",
        "nix-shell",
        "node",
        "nohup",
        "npm",
        "npx",
        "nu",
        "nvim",
        "osascript",
        "perl",
        "php",
        "pip",
        "pipx",
        "pkexec",
        "pnpm",
        "podman",
        "powershell",
        "pwsh",
        "python",
        "rsync",
        "ruby",
        "runas",
        "rundll32",
        "schtasks",
        "scp",
        "screen",
        "script",
        "sed",
        "setsid",
        "sftp",
        "sh",
        "ssh",
        "stdbuf",
        "strace",
        "su",
        "sudo",
        "systemd-run",
        "tar",
        "tclsh",
        "time",
        "timeout",
        "tmux",
        "uv",
        "uvx",
        "vi",
        "vim",
        "vscode",
        "watch",
        "wscript",
        "wsl",
        "xargs",
        "yarn",
        "zip",
        "zsh",
    ];
    let names = [Some(path.to_owned()), path.canonicalize().ok()];
    names.iter().flatten().any(|p| {
        let name = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
        THEM.contains(&bare)
    })
}

pub(crate) fn is_program(path: &Path) -> bool {
    let Ok(about) = fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    let runs = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let runs = path
        .extension()
        .is_some_and(|e| ["exe", "com"].iter().any(|k| e.eq_ignore_ascii_case(k)));
    about.is_file() && runs
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_gives_no_right() {
        let folder = crate::tests::folder("rights");
        assert_eq!(Rights::load(&folder).unwrap(), Rights::default());
        fs::write(folder.join("rights.json"), "{\"folders\":[{\"path\":\"/\"").unwrap();
        assert!(Rights::load(&folder).is_err());
        fs::write(folder.join("rights.json"), "{\"everything\":true}").unwrap();
        assert!(Rights::load(&folder).is_err());
        // Written by something else than a choice made here.
        for bad in ["/", "docs", "/home/ada/.ssh"] {
            let text = serde_json::json!({ "folders": [{ "path": bad, "write": true, "ask": "never" }] });
            fs::write(folder.join("rights.json"), text.to_string()).unwrap();
            assert!(Rights::load(&folder).is_err(), "{bad}");
        }
        let mut chosen = Rights::default();
        chosen.allow_folder(&folder, true, Ask::App).unwrap();
        chosen.save(&folder).unwrap();
        assert_eq!(Rights::load(&folder).unwrap(), chosen);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn what_cannot_be_allowed() {
        let folder = crate::tests::folder("allow");
        let mut r = Rights::default();
        assert!(r.allow_folder(Path::new("/"), false, Ask::Here).is_err());
        assert!(r.allow_folder(&folder.join("absent"), false, Ask::Here).is_err());
        fs::create_dir(folder.join(".ssh")).unwrap();
        assert!(r.allow_folder(&folder.join(".ssh"), false, Ask::Here).is_err());
        fs::write(folder.join("text"), "x").unwrap();
        assert!(r.allow_program(&folder.join("text"), Ask::Here).is_err());
        assert!(r.allow_program(Path::new("ls"), Ask::Here).is_err());
        r.allow_program(Path::new("/bin/ls"), Ask::Here).unwrap();
        r.allow_folder(&folder, false, Ask::Here).unwrap();
        r.allow_folder(&folder, true, Ask::App).unwrap();
        assert_eq!(
            (r.folders.len(), r.folders[0].write, r.folders[0].ask),
            (1, true, Ask::App)
        );
        assert!(r.take_back(Path::new("/bin/ls")) && !r.take_back(Path::new("/bin/ls")));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_coding_agent_is_allowed_by_its_name_and_its_program() {
        let folder = crate::tests::folder("allow-agent");
        let program = folder.join("claude-agent-acp");
        fs::write(&program, "#!/bin/sh\n").unwrap();
        let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(&program, runs).unwrap();
        let mut r = Rights::default();
        assert!(r.allow_agent("another", None, false, Ask::Here).is_err());
        assert!(r.allow_agent("codex", Some(&program), false, Ask::Here).is_err());
        assert!(
            r.allow_agent("claude", Some(Path::new("/bin/sh")), false, Ask::Here)
                .is_err()
        );
        r.allow_agent("claude", Some(&program), false, Ask::Here).unwrap();
        r.allow_agent("claude", Some(&program), true, Ask::App).unwrap();
        assert_eq!(
            (r.agents.len(), r.agents[0].commands, r.agents[0].ask),
            (1, true, Ask::App)
        );
        r.save(&folder).unwrap();
        assert_eq!(Rights::load(&folder).unwrap(), r);
        // Another program written under its name is not one that was chosen here.
        let text = serde_json::json!({ "agents": [{ "id": "claude", "path": "/bin/sh" }] });
        fs::write(folder.join("rights.json"), text.to_string()).unwrap();
        assert!(Rights::load(&folder).is_err());
        assert!(r.take_agent_back("claude") && !r.take_agent_back("claude"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn programs_that_run_anything_are_known() {
        for path in [
            "/bin/bash",
            "/usr/bin/python3.14",
            "C:/Windows/System32/cmd.exe",
            "/usr/bin/env",
            // `git -c alias.x='!anything' x`
            "/usr/bin/git",
        ] {
            assert!(runs_anything(Path::new(path)), "{path}");
        }
        for path in ["/usr/bin/libreoffice", "/opt/shotwell", "/usr/bin/pdftotext"] {
            assert!(!runs_anything(Path::new(path)), "{path}");
        }
    }
}
