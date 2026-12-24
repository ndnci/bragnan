//! Choosing the rights, on this computer, and keeping them.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use crate::rights::{Ask, Folder, Program, Rights};

impl Rights {
    fn file(folder: &Path) -> PathBuf {
        folder.join("rights.json")
    }

    /// A file that cannot be read gives no right: never more than what the person chose.
    pub fn load(folder: &Path) -> Result<Self> {
        match fs::read_to_string(Self::file(folder)) {
            Ok(text) => serde_json::from_str(&text).context("the rights of this computer cannot be read"),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).context("the rights of this computer cannot be read"),
        }
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        crate::write_whole(
            &Self::file(folder),
            serde_json::to_string_pretty(self)?.as_bytes(),
        )
    }

    /// Lets Bragnan in a folder, or changes what it may do there.
    pub fn allow_folder(&mut self, path: &Path, write: bool, ask: Ask) -> Result<()> {
        let path = path
            .canonicalize()
            .with_context(|| format!("{} is not here", path.display()))?;
        if !path.is_dir() {
            bail!("{} is not a folder", path.display());
        }
        if path.parent().is_none() {
            bail!("the whole computer cannot be allowed: choose a folder");
        }
        if crate::files::secret(&path) {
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

    /// Takes a folder or a program back. True when there was one.
    pub fn take_back(&mut self, path: &Path) -> bool {
        let before = self.folders.len() + self.programs.len();
        self.folders.retain(|f| f.path != path);
        self.programs.retain(|p| p.path != path);
        before != self.folders.len() + self.programs.len()
    }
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

/// A program that runs whatever it is given: the person is told so before allowing it.
pub fn runs_anything(path: &Path) -> bool {
    const THEM: &[&str] = &[
        "ash",
        "awk",
        "bash",
        "bun",
        "busybox",
        "cmd",
        "csh",
        "cscript",
        "dash",
        "deno",
        "docker",
        "doas",
        "env",
        "fish",
        "find",
        "gawk",
        "ksh",
        "lua",
        "mshta",
        "nix-shell",
        "node",
        "nu",
        "osascript",
        "perl",
        "php",
        "pkexec",
        "podman",
        "powershell",
        "pwsh",
        "python",
        "rundll32",
        "ruby",
        "sh",
        "ssh",
        "su",
        "sudo",
        "tclsh",
        "wscript",
        "wsl",
        "xargs",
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

    #[test]
    fn programs_that_run_anything_are_known() {
        for path in [
            "/bin/bash",
            "/usr/bin/python3.14",
            "C:/Windows/System32/cmd.exe",
            "/usr/bin/env",
        ] {
            assert!(runs_anything(Path::new(path)), "{path}");
        }
        for path in ["/usr/bin/git", "/usr/bin/libreoffice", "/opt/shotwell"] {
            assert!(!runs_anything(Path::new(path)), "{path}");
        }
    }
}
