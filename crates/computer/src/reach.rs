//! What stays out of reach inside an allowed folder. Places come first, as they really are on the disk: what
//! Bragnan keeps for itself, the settings of the programs in the person's folder, the programs that are
//! allowed. Names come second, for keys and for what starts by itself anywhere else: that list can never be
//! whole, and the documentation says so.

use std::io;
use std::path::{Component, Path, PathBuf};

use crate::answer::Failed;
use crate::order::What;
use crate::rights::{Folder, Rights};

/// The rights, and the places of this computer that they never open.
#[derive(Debug, Clone)]
pub struct Reach {
    pub rights: Rights,
    /// The person's own folder.
    home: Option<PathBuf>,
    /// Of Bragnan: its rights, its journal, its sessions. Neither read nor changed.
    own: Vec<PathBuf>,
    /// What runs: the allowed programs, each link that leads to them, the folders where programs are looked
    /// for by name. Read, never changed.
    runs: Vec<PathBuf>,
}

impl Reach {
    /// `own` is the folder that holds the rights.
    pub fn new(rights: Rights, own: &Path) -> Self {
        let named = std::env::var_os("PATH").unwrap_or_default();
        let named = std::env::split_paths(&named)
            .filter(|p| p.is_absolute())
            .collect();
        Self::on(rights, own, std::env::home_dir().as_deref(), named)
    }

    pub(crate) fn on(rights: Rights, own: &Path, home: Option<&Path>, named: Vec<PathBuf>) -> Self {
        let mut runs = Vec::new();
        let agents = rights.agents.iter().map(|a| &a.path);
        for path in rights
            .programs
            .iter()
            .map(|p| &p.path)
            .chain(agents)
            .chain(&named)
        {
            runs.extend(trail(path));
        }
        // The folder above holds the other sessions of the same program.
        let own = [Some(own), own.parent()]
            .into_iter()
            .flatten()
            .flat_map(trail)
            .collect();
        Self {
            home: home.map(|h| real(h).unwrap_or_else(|_| h.to_owned())),
            own,
            runs,
            rights,
        }
    }

    /// Whether something at `whole`, a real path that `folder` covers, may be read or changed.
    pub fn check(&self, folder: &Folder, whole: &Path, write: bool) -> Result<(), Failed> {
        if self.kept(folder, whole, write) {
            return Err(Failed::Kept);
        }
        if self.rights.folder_of(whole) != Some(folder) || write && !folder.write {
            return Err(Failed::NotAllowed);
        }
        Ok(())
    }

    /// Whether the files of an order can be opened at all, as far as their paths say: nobody is asked about
    /// what would be refused after a yes. Of several files, one that can is enough: the others are told one by
    /// one. Nothing is touched, and all of it is checked again when it is done.
    pub fn check_order(&self, what: &What) -> Result<(), Failed> {
        let one = |path: &Path| {
            let folder = self.rights.folder_of(path).ok_or(Failed::NotAllowed)?;
            self.check(folder, path, what.changes())
        };
        let each: Vec<Result<(), Failed>> = match what {
            What::Rights {} | What::Run { .. } | What::Code { .. } => return Ok(()),
            What::Move { moves } => moves
                .iter()
                .map(|m| one(&m.from).and_then(|()| one(&m.to)))
                .collect(),
            _ => what.paths().iter().map(|(path, _)| one(path)).collect(),
        };
        match each.iter().any(Result::is_ok) {
            true => Ok(()),
            false => each.into_iter().next().unwrap_or(Ok(())),
        }
    }

    /// Whether a name may be shown in what a folder holds.
    pub fn shows(&self, whole: &Path) -> bool {
        sayable(whole)
            && self
                .rights
                .folder_of(whole)
                .is_some_and(|f| !self.kept(f, whole, false))
    }

    fn kept(&self, folder: &Folder, whole: &Path, write: bool) -> bool {
        let one_of = |places: &[PathBuf]| places.iter().any(|p| under(whole, p));
        if secret(whole) || one_of(&self.own) {
            return true;
        }
        // Someone who lets Bragnan in the settings of a program chose that folder, or one inside it.
        if let Some(settings) = self.settings(whole)
            && !under(&folder.path, &settings)
        {
            return true;
        }
        write && (starts_by_itself(whole) || one_of(&self.runs))
    }

    /// The folder of settings that `whole` is in or that it is, straight in the person's folder: `.config`,
    /// `.mozilla`, `AppData`, `Library`… Programs keep there what signs the person in and what starts with them.
    fn settings(&self, whole: &Path) -> Option<PathBuf> {
        let home = self.home.as_ref()?;
        if !under(whole, home) {
            return None;
        }
        let first = whole.components().nth(home.components().count())?;
        let name = first.as_os_str().to_string_lossy().to_lowercase();
        (name.starts_with('.') || ["appdata", "library", "snap"].contains(&name.as_str()))
            .then(|| home.join(first))
    }

    /// Whether what is at `whole` may leave its place, to another or to the bin. With a folder goes all it
    /// holds, and what is kept by where it is would not be there any more.
    pub fn check_leaves(&self, whole: &Path, is_folder: bool) -> Result<(), Failed> {
        let holds = |places: &[PathBuf]| places.iter().any(|p| under(p, whole));
        if holds(&self.own) || holds(&self.runs) || self.home.as_ref().is_some_and(|h| under(h, whole)) {
            return Err(Failed::Kept);
        }
        if is_folder && self.settings(whole).is_some() {
            return Err(Failed::Kept);
        }
        // Another allowed folder is inside: it would go around what was said of it.
        if self.rights.folders.iter().any(|f| under(&f.path, whole)) {
            return Err(Failed::NotAllowed);
        }
        Ok(())
    }
}

/// Where a path really is, as the system writes it: links followed, and the names as they are on the disk,
/// where another spelling opens the same file.
pub fn real(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize().map(plain)
}

/// Windows gives `\\?\C:\…`, that nobody writes.
#[cfg(windows)]
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

#[cfg(not(windows))]
fn plain(path: PathBuf) -> PathBuf {
    path
}

/// Whether `path` is `root` or inside it. Most disks of Windows and of macOS do not mind capitals.
pub fn under(path: &Path, root: &Path) -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        let folded = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        return folded(path).starts_with(folded(root));
    }
    path.starts_with(root)
}

/// The path, and each one that it leads to by a link, until there is none: changing any of them changes what
/// is at its end.
fn trail(path: &Path) -> Vec<PathBuf> {
    let mut all = vec![path.to_owned()];
    // A link that goes in circles leads nowhere.
    while all.len() < 40 {
        let Some(last) = all.last().cloned() else { break };
        let link = last
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .find_map(|p| Some((p.to_owned(), std::fs::read_link(p).ok()?)));
        let Some((from, to)) = link else { break };
        let rest = last.strip_prefix(&from).unwrap_or(Path::new("")).to_owned();
        let to = from.parent().unwrap_or(Path::new("/")).join(to);
        let to = if rest.as_os_str().is_empty() {
            to
        } else {
            to.join(rest)
        };
        all.push(without_dots(&to));
    }
    all.extend(real(path));
    all
}

fn without_dots(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// A name that can be asked for: text, and nothing in it that writes elsewhere on a screen.
pub fn sayable(path: &Path) -> bool {
    path.to_str().is_some_and(|p| !p.chars().any(char::is_control))
}

/// Windows opens the same file by names that do not look like its own: `.env::$DATA`, `.env.`, `SSH~1`.
pub fn another_spelling(path: &Path) -> bool {
    path.components().any(|c| {
        let Component::Normal(name) = c else { return false };
        let name = name.to_string_lossy();
        let short = name
            .split_once('~')
            .is_some_and(|(_, after)| after.starts_with(|c: char| c.is_ascii_digit()));
        short || name.contains(':') || name.ends_with(['.', ' '])
    })
}

fn names(path: &Path) -> impl Iterator<Item = String> + '_ {
    path.components().filter_map(|c| match c {
        Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
        _ => None,
    })
}

/// Holds keys, passwords or the sessions of a browser: never read, never written, wherever it is.
pub fn secret(path: &Path) -> bool {
    const ANYWHERE: &[&str] = &[
        ".ssh",
        ".gnupg",
        ".aws",
        ".azure",
        ".kube",
        ".docker",
        ".password-store",
        ".pki",
        ".mozilla",
        ".thunderbird",
        ".netrc",
        "_netrc",
        ".git-credentials",
        ".npmrc",
        ".pypirc",
        ".pgpass",
        ".my.cnf",
        ".vault-token",
        ".env",
        ".envrc",
        ".bragnan",
        "com.bragnan.desktop",
        "com.bitwarden.desktop",
        "credentials.toml",
        "keychains",
        "keyrings",
        "kwalletd",
        "id_rsa",
        "id_dsa",
        "id_ecdsa",
        "id_ed25519",
    ];
    const IN_SETTINGS: &[&str] = &[
        "1password",
        "bitwarden",
        "bitwarden cli",
        "bragnan",
        "bravesoftware",
        "chromium",
        "firefox",
        "gcloud",
        "gh",
        "google",
        "google-chrome",
        "keepassxc",
        "librewolf",
        "microsoft-edge",
        "mozilla",
        "opera",
        "protonpass",
        "rclone",
        "safari",
        "cookies",
        "thunderbird",
        "vivaldi",
        "credentials",
        "protect",
        "vault",
    ];
    const SETTINGS: &[&str] = &[
        ".config",
        ".local",
        ".var",
        "snap",
        "appdata",
        "application support",
        "library",
    ];
    const KEY_FILES: &[&str] = &[".kdbx", ".pem", ".p12", ".pfx", ".ppk", ".keystore", ".jks"];
    // `.env.local`, `.env.production`… but not the examples that go with a project.
    const EXAMPLES: &[&str] = &[".example", ".sample", ".template", ".dist"];
    let mut settings = false;
    for name in names(path) {
        let key_file = KEY_FILES.iter().any(|end| name.ends_with(end));
        let variables = name.starts_with(".env.") && !EXAMPLES.iter().any(|end| name.ends_with(end));
        let password_app = name.ends_with(".com.1password");
        if key_file
            || variables
            || password_app
            || ANYWHERE.contains(&name.as_str())
            || settings && IN_SETTINGS.contains(&name.as_str())
        {
            return true;
        }
        settings |= SETTINGS.contains(&name.as_str());
    }
    false
}

/// Runs by itself, at the next start of the computer or of a program: never written, wherever it is.
fn starts_by_itself(path: &Path) -> bool {
    const ANYWHERE: &[&str] = &[
        ".bashrc",
        ".bash_profile",
        ".bash_login",
        ".bash_logout",
        ".bash_aliases",
        ".profile",
        ".zshrc",
        ".zshenv",
        ".zprofile",
        ".zlogin",
        ".zlogout",
        ".xprofile",
        ".xinitrc",
        ".xsession",
        ".xsessionrc",
        ".vimrc",
        ".tmux.conf",
        ".emacs.d",
        ".cargo",
        ".claude",
        ".codex",
        ".copilot",
        ".cursor",
        ".devcontainer",
        ".gemini",
        ".git",
        ".gitconfig",
        ".husky",
        ".idea",
        ".mcp.json",
        ".opencode",
        ".vibe",
        ".vscode",
        "autostart",
        "launchagents",
        "launchdaemons",
        "opencode.json",
        "opencode.jsonc",
        "site-packages",
        "startup",
        "profile.ps1",
        "microsoft.powershell_profile.ps1",
    ];
    let names: Vec<String> = names(path).collect();
    names.iter().any(|n| ANYWHERE.contains(&n.as_str()))
        || names.windows(2).any(|two| {
            matches!(
                (two[0].as_str(), two[1].as_str()),
                (
                    ".config",
                    "systemd"
                        | "fish"
                        | "nvim"
                        | "environment.d"
                        | "git"
                        | "tmux"
                        | "sway"
                        | "i3"
                        | "hypr"
                        | "plasma-workspace"
                ) | (".local", "bin")
                    | ("share", "applications" | "systemd" | "dbus-1")
            )
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn browsers_are_known_by_where_they_keep_things() {
        for kept in [
            "/home/ada/.config/google-chrome/Default/Cookies",
            "/Users/ada/Library/Application Support/Firefox/Profiles",
            "/home/ada/passwords.kdbx",
            "/home/ada/site/.env.local",
            "/Users/ada/Library/Group Containers/2BUA8C4S2C.com.1password/x",
        ] {
            assert!(secret(Path::new(kept)), "{kept}");
        }
        for fine in [
            "/home/ada/Documents/Firefox/notes.txt",
            "/home/ada/.config/app.toml",
            "/home/ada/.env.example",
        ] {
            assert!(!secret(Path::new(fine)), "{fine}");
        }
    }

    #[test]
    fn other_spellings_of_windows_are_known() {
        for odd in ["a/.env::$DATA", "a/SSH~1/config", "a/.env.", "a/.env "] {
            assert!(another_spelling(Path::new(odd)), "{odd}");
        }
        for fine in ["a/.env", "a/~notes.txt", "a/b~c", "../a"] {
            assert!(!another_spelling(Path::new(fine)), "{fine}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn each_link_to_a_program_is_known() {
        let root = real(&crate::tests::folder("trail")).unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        std::fs::write(root.join("real/tool"), "x").unwrap();
        std::os::unix::fs::symlink("real", root.join("second")).unwrap();
        std::os::unix::fs::symlink(root.join("second"), root.join("first")).unwrap();
        let all = trail(&root.join("first/tool"));
        for on_the_way in ["first/tool", "second/tool", "real/tool"] {
            assert!(all.contains(&root.join(on_the_way)), "{on_the_way}: {all:?}");
        }
        std::os::unix::fs::symlink("round", root.join("round")).unwrap();
        assert!(trail(&root.join("round")).len() <= 40);
        std::fs::remove_dir_all(root).unwrap();
    }
}
