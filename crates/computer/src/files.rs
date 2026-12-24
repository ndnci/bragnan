//! Files, inside the allowed folders only. Each folder is opened once and everything is reached from it:
//! `cap-std` refuses a path that leaves it, by `..` or by a link, when it is opened and not only before.

use std::io::{self, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions};
use uuid::Uuid;

use crate::answer::{Entries, Entry, Failed, Kind};
use crate::rights::{Folder, Rights};

/// The largest file that travels.
pub const LARGEST: u64 = 10 * 1024 * 1024;
/// The most names one answer gives.
pub const NAMES: usize = 1000;
/// The most names a search looks at, and how deep it goes.
const LOOKED_AT: usize = 200_000;
const DEPTH: usize = 24;

impl From<io::Error> for Failed {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound => Self::Missing,
            io::ErrorKind::AlreadyExists => Self::Exists,
            io::ErrorKind::NotADirectory => Self::NotAFolder,
            io::ErrorKind::IsADirectory => Self::NotAFile,
            _ => Self::System { said: e.to_string() },
        }
    }
}

type Done<T> = Result<T, Failed>;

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
        "keychains",
        "keyrings",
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
    let mut settings = false;
    for name in names(path) {
        let key_file = [".kdbx", ".pem", ".p12", ".pfx", ".ppk", ".keystore", ".jks"]
            .iter()
            .any(|end| name.ends_with(end));
        if key_file || ANYWHERE.contains(&name.as_str()) || settings && IN_SETTINGS.contains(&name.as_str()) {
            return true;
        }
        settings |= SETTINGS.contains(&name.as_str());
    }
    false
}

/// Runs by itself, at the next start of the computer or of a program: never written.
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
        ".xprofile",
        ".xinitrc",
        ".xsession",
        ".xsessionrc",
        ".vimrc",
        ".git",
        ".gitconfig",
        ".husky",
        ".vscode",
        "autostart",
        "launchagents",
        "launchdaemons",
        "startup",
        "profile.ps1",
        "microsoft.powershell_profile.ps1",
    ];
    let names: Vec<String> = names(path).collect();
    names.iter().any(|n| ANYWHERE.contains(&n.as_str()))
        || names.windows(2).any(|two| {
            matches!(
                (two[0].as_str(), two[1].as_str()),
                (".config", "systemd" | "fish" | "nvim" | "environment.d" | "git")
                    | (".local", "bin")
                    | ("share", "applications" | "systemd")
            )
        })
}

fn names(path: &Path) -> impl Iterator<Item = String> + '_ {
    path.components().filter_map(|c| match c {
        Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
        _ => None,
    })
}

/// A path that was found to be inside an allowed folder, links followed.
#[derive(Debug)]
struct Place<'a> {
    folder: &'a Folder,
    dir: Dir,
    /// From the folder.
    rest: PathBuf,
}

impl Place<'_> {
    fn whole(&self) -> PathBuf {
        self.folder.path.join(&self.rest)
    }

    fn same(&self, other: &Self) -> bool {
        self.folder == other.folder
    }
}

/// What a link leads to must be in the same allowed folder: the question that was asked was about it.
fn check(rights: &Rights, folder: &Folder, rest: &Path, write: bool) -> Done<()> {
    let whole = folder.path.join(rest);
    if secret(&whole) || write && starts_by_itself(&whole) {
        return Err(Failed::Kept);
    }
    if rights.folder_of(&whole) != Some(folder) || write && !folder.write {
        return Err(Failed::NotAllowed);
    }
    Ok(())
}

fn open<'a>(rights: &'a Rights, path: &Path) -> Done<(&'a Folder, Dir, PathBuf)> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(Failed::NotAllowed);
    }
    let folder = rights.folder_of(path).ok_or(Failed::NotAllowed)?;
    let rest = path.strip_prefix(&folder.path).map_err(|_| Failed::NotAllowed)?;
    let dir = Dir::open_ambient_dir(&folder.path, ambient_authority())?;
    Ok((folder, dir, rest.to_owned()))
}

/// Leaving the folder is an error of its own for the system: it is said as what it is.
fn left(dir: &Dir, rest: &Path, e: io::Error) -> Failed {
    match e.kind() {
        io::ErrorKind::PermissionDenied if dir.symlink_metadata(rest).is_ok_and(|m| m.is_symlink()) => {
            Failed::NotAllowed
        }
        _ if e.to_string().contains("outside of the filesystem") => Failed::NotAllowed,
        _ => e.into(),
    }
}

/// Something that is there.
fn existing<'a>(rights: &'a Rights, path: &Path, write: bool) -> Done<Place<'a>> {
    let (folder, dir, rest) = open(rights, path)?;
    check(rights, folder, &rest, write)?;
    let rest = match rest.as_os_str().is_empty() {
        true => PathBuf::from("."),
        false => dir.canonicalize(&rest).map_err(|e| left(&dir, &rest, e))?,
    };
    check(rights, folder, &rest, write)?;
    Ok(Place { folder, dir, rest })
}

/// A name in a folder that is there: what it leads to, when it is a link, is not looked at.
fn name_in<'a>(rights: &'a Rights, path: &Path) -> Done<Place<'a>> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Failed::NotAllowed);
    };
    let (folder, _, rest) = open(rights, path)?;
    check(rights, folder, &rest, true)?;
    // The allowed folder itself is never moved, deleted or written in the place of.
    if rest.as_os_str().is_empty() {
        return Err(Failed::NotAllowed);
    }
    let mut place = existing(rights, parent, true)?;
    place.rest.push(name);
    check(rights, place.folder, &place.rest, true)?;
    Ok(place)
}

/// Another allowed folder is inside: moving or deleting it all would go around what was said of it.
fn holds_another(rights: &Rights, whole: &Path) -> bool {
    rights.folders.iter().any(|f| f.path.starts_with(whole))
}

fn entry(path: PathBuf, about: &cap_std::fs::Metadata) -> Entry {
    let kind = match about.file_type() {
        t if t.is_symlink() => Kind::Link,
        t if t.is_dir() => Kind::Folder,
        t if t.is_file() => Kind::File,
        _ => Kind::Other,
    };
    Entry {
        path,
        kind,
        size: (kind == Kind::File).then(|| about.len()),
        changed: about.modified().ok().map(|t| t.into_std().into()),
    }
}

pub fn list(rights: &Rights, path: &Path) -> Done<Entries> {
    let place = existing(rights, path, false)?;
    let mut entries = Vec::new();
    for found in place.dir.read_dir(&place.rest)? {
        let found = found?;
        let whole = path.join(found.file_name());
        // A name that is not text cannot be said, nor asked for.
        if secret(&whole) || whole.to_str().is_none() {
            continue;
        }
        if let Ok(about) = place.dir.symlink_metadata(place.rest.join(found.file_name())) {
            entries.push(entry(whole, &about));
        }
    }
    entries.sort_by(|a, b| (a.kind != Kind::Folder, &a.path).cmp(&(b.kind != Kind::Folder, &b.path)));
    let more = entries.len() > NAMES;
    entries.truncate(NAMES);
    Ok(Entries { entries, more })
}

/// By name, without following links.
pub fn find(rights: &Rights, path: &Path, words: &str) -> Done<Entries> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Err(Failed::Content);
    }
    let place = existing(rights, path, false)?;
    let (mut entries, mut looked, mut more) = (Vec::new(), 0, false);
    let mut todo = vec![(place.rest.clone(), 0)];
    'all: while let Some((folder, depth)) = todo.pop() {
        // One that cannot be opened is left out: the others still count.
        let Ok(inside) = place.dir.read_dir(&folder) else {
            continue;
        };
        for found in inside.flatten() {
            looked += 1;
            if looked > LOOKED_AT || entries.len() == NAMES {
                more = true;
                break 'all;
            }
            let rest = folder.join(found.file_name());
            let Ok(about) = place.dir.symlink_metadata(&rest) else {
                continue;
            };
            if rest.to_str().is_none() || check(rights, place.folder, &rest, false).is_err() {
                continue;
            }
            let name = found.file_name().to_string_lossy().to_lowercase();
            if about.is_dir() {
                if depth < DEPTH {
                    todo.push((rest.clone(), depth + 1));
                } else {
                    more = true;
                }
            }
            if words.iter().all(|w| name.contains(w)) {
                let whole = place.folder.path.join(rest.strip_prefix(".").unwrap_or(&rest));
                entries.push(entry(whole, &about));
            }
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Entries { entries, more })
}

/// The whole file, in Base64.
pub fn read(rights: &Rights, path: &Path) -> Done<String> {
    let place = existing(rights, path, false)?;
    // Looked at before it is opened: opening a pipe would wait for its other end.
    if !place.dir.metadata(&place.rest)?.is_file() {
        return Err(Failed::NotAFile);
    }
    let file = place.dir.open(&place.rest)?;
    let about = file.metadata()?;
    let mut bytes = Vec::new();
    file.take(LARGEST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LARGEST {
        return Err(Failed::TooLarge {
            size: about.len(),
            limit: LARGEST,
        });
    }
    Ok(STANDARD.encode(bytes))
}

pub fn write(rights: &Rights, path: &Path, content: &str, replace: bool) -> Done<()> {
    let bytes = STANDARD.decode(content).map_err(|_| Failed::Content)?;
    if bytes.len() as u64 > LARGEST {
        return Err(Failed::TooLarge {
            size: bytes.len() as u64,
            limit: LARGEST,
        });
    }
    let mut place = name_in(rights, path)?;
    let before = match place.dir.symlink_metadata(&place.rest) {
        Ok(_) if !replace => return Err(Failed::Exists),
        // What a link leads to is what is replaced, where it is allowed.
        Ok(m) if m.is_symlink() => {
            place = existing(rights, path, true)?;
            Some(place.dir.metadata(&place.rest)?)
        }
        Ok(m) => Some(m),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if before.as_ref().is_some_and(|m| !m.is_file()) {
        return Err(Failed::NotAFile);
    }
    let mut new = OpenOptions::new();
    new.write(true).create_new(true);
    let beside = place
        .rest
        .with_file_name(format!(".bragnan-{}.tmp", Uuid::new_v4().simple()));
    let done = (|| {
        let mut file = place.dir.open_with(&beside, &new)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        if let Some(before) = &before {
            file.set_permissions(before.permissions())?;
            return place.dir.rename(&beside, &place.dir, &place.rest);
        }
        // A link is made only when nothing took the name in between; the first name then goes.
        match place.dir.hard_link(&beside, &place.dir, &place.rest) {
            Ok(()) => place.dir.remove_file(&beside),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
            // Some disks have no such links.
            Err(_) if place.dir.symlink_metadata(&place.rest).is_err() => {
                place.dir.rename(&beside, &place.dir, &place.rest)
            }
            Err(e) => Err(e),
        }
    })();
    if done.is_err() {
        place.dir.remove_file(&beside).ok();
    }
    Ok(done?)
}

pub fn make_folder(rights: &Rights, path: &Path) -> Done<()> {
    let place = name_in(rights, path)?;
    Ok(place.dir.create_dir(&place.rest)?)
}

/// Never over something else.
pub fn move_to(rights: &Rights, from: &Path, to: &Path) -> Done<()> {
    let (from, to) = (name_in(rights, from)?, name_in(rights, to)?);
    from.dir.symlink_metadata(&from.rest)?;
    if holds_another(rights, &from.whole()) {
        return Err(Failed::NotAllowed);
    }
    if to.dir.symlink_metadata(&to.rest).is_ok() {
        return Err(Failed::Exists);
    }
    if from.same(&to) {
        return Ok(from.dir.rename(&from.rest, &from.dir, &to.rest)?);
    }
    Ok(from.dir.rename(&from.rest, &to.dir, &to.rest)?)
}

/// To the bin of the system, from where the person takes it back.
pub fn delete(rights: &Rights, path: &Path) -> Done<()> {
    let place = name_in(rights, path)?;
    place.dir.symlink_metadata(&place.rest)?;
    let whole = place.whole();
    if holds_another(rights, &whole) {
        return Err(Failed::NotAllowed);
    }
    trash::delete(whole).map_err(|e| Failed::System { said: e.to_string() })
}

/// Where a program starts: the real path of an allowed folder.
pub fn start_in(rights: &Rights, path: &Path) -> Done<PathBuf> {
    let place = existing(rights, path, true)?;
    if !place.dir.metadata(&place.rest)?.is_dir() {
        return Err(Failed::NotAFolder);
    }
    Ok(place.whole())
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::rights::Ask;

    /// `<temporary>/in` is allowed, `<temporary>/out` is not.
    fn home(what: &str, write: bool) -> (PathBuf, Rights) {
        let root = crate::tests::folder(what).canonicalize().unwrap();
        for f in ["in/sub", "out"] {
            fs::create_dir_all(root.join(f)).unwrap();
        }
        fs::write(root.join("in/a.txt"), "inside").unwrap();
        fs::write(root.join("out/b.txt"), "outside").unwrap();
        let mut rights = Rights::default();
        rights.allow_folder(&root.join("in"), write, Ask::App).unwrap();
        (root, rights)
    }

    fn text(encoded: Done<String>) -> String {
        String::from_utf8(STANDARD.decode(encoded.unwrap()).unwrap()).unwrap()
    }

    #[test]
    fn no_path_leaves_the_folder() {
        let (root, rights) = home("leave", true);
        symlink("../out/b.txt", root.join("in/link")).unwrap();
        symlink(root.join("out"), root.join("in/away")).unwrap();
        symlink("a.txt", root.join("in/near")).unwrap();
        assert_eq!(text(read(&rights, &root.join("in/a.txt"))), "inside");
        assert_eq!(text(read(&rights, &root.join("in/near"))), "inside");
        for bad in [
            "in/../out/b.txt",
            "in/link",
            "in/away/b.txt",
            "out/b.txt",
            "in/sub/../../out/b.txt",
        ] {
            let path = root.join(bad);
            assert_eq!(read(&rights, &path), Err(Failed::NotAllowed), "{bad}");
            assert_eq!(
                write(&rights, &path, "eA==", true),
                Err(Failed::NotAllowed),
                "{bad}"
            );
        }
        assert_eq!(read(&rights, Path::new("in/a.txt")), Err(Failed::NotAllowed));
        assert!(list(&rights, &root.join("in/away")).is_err());
        assert!(make_folder(&rights, &root.join("in/away/new")).is_err());
        assert!(move_to(&rights, &root.join("in/a.txt"), &root.join("in/away/a.txt")).is_err());
        assert!(move_to(&rights, &root.join("in/away/b.txt"), &root.join("in/b.txt")).is_err());
        assert!(delete(&rights, &root.join("in/away/b.txt")).is_err());
        assert!(start_in(&rights, &root.join("in/away")).is_err());
        assert_eq!(fs::read_to_string(root.join("out/b.txt")).unwrap(), "outside");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_link_does_not_go_around_what_is_said_of_a_folder_inside() {
        let (root, mut rights) = home("inner", true);
        fs::write(root.join("in/sub/c.txt"), "asked").unwrap();
        rights
            .allow_folder(&root.join("in/sub"), false, Ask::Here)
            .unwrap();
        symlink("sub/c.txt", root.join("in/link")).unwrap();
        assert_eq!(read(&rights, &root.join("in/link")), Err(Failed::NotAllowed));
        assert_eq!(
            write(&rights, &root.join("in/link"), "eA==", true),
            Err(Failed::NotAllowed)
        );
        assert_eq!(delete(&rights, &root.join("in/sub")), Err(Failed::NotAllowed));
        assert_eq!(
            move_to(&rights, &root.join("in/sub"), &root.join("in/other")),
            Err(Failed::NotAllowed)
        );
        assert!(
            find(&rights, &root.join("in"), "c.txt")
                .unwrap()
                .entries
                .is_empty()
        );
        assert_eq!(text(read(&rights, &root.join("in/sub/c.txt"))), "asked");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn keys_and_passwords_stay_out_of_reach() {
        let (root, rights) = home("keys", true);
        fs::create_dir_all(root.join("in/.ssh")).unwrap();
        fs::write(root.join("in/.ssh/config"), "x").unwrap();
        fs::write(root.join("in/.env"), "KEY=x").unwrap();
        symlink(".ssh/config", root.join("in/innocent")).unwrap();
        for bad in ["in/.ssh/config", "in/.SSH/config", "in/innocent", "in/.env"] {
            assert_eq!(read(&rights, &root.join(bad)).unwrap_err(), Failed::Kept, "{bad}");
        }
        let seen = list(&rights, &root.join("in")).unwrap().entries;
        assert!(!seen.iter().any(|e| secret(&e.path)), "{seen:?}");
        assert!(
            find(&rights, &root.join("in"), "config")
                .unwrap()
                .entries
                .is_empty()
        );
        for bad in [
            "in/.bashrc",
            "in/.git/hooks/pre-commit",
            "in/.config/autostart/x.desktop",
            "in/.local/bin/ls",
        ] {
            assert_eq!(
                write(&rights, &root.join(bad), "eA==", false),
                Err(Failed::Kept),
                "{bad}"
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn browsers_are_known_by_where_they_keep_things() {
        assert!(secret(Path::new(
            "/home/ada/.config/google-chrome/Default/Cookies"
        )));
        assert!(secret(Path::new(
            "/Users/ada/Library/Application Support/Firefox/Profiles"
        )));
        assert!(secret(Path::new("/home/ada/passwords.kdbx")));
        for fine in [
            "/home/ada/Documents/Firefox/notes.txt",
            "/home/ada/.config/app.toml",
            "/home/ada/.env.example",
        ] {
            assert!(!secret(Path::new(fine)), "{fine}");
        }
    }

    #[test]
    fn a_folder_to_read_is_not_written() {
        let (root, rights) = home("readonly", false);
        let a = root.join("in/a.txt");
        assert_eq!(write(&rights, &a, "eA==", true), Err(Failed::NotAllowed));
        assert_eq!(delete(&rights, &a), Err(Failed::NotAllowed));
        assert_eq!(move_to(&rights, &a, &root.join("in/b")), Err(Failed::NotAllowed));
        assert_eq!(
            make_folder(&rights, &root.join("in/new")),
            Err(Failed::NotAllowed)
        );
        assert_eq!(text(read(&rights, &a)), "inside");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn writing_replaces_only_when_asked() {
        let (root, rights) = home("write", true);
        let (a, new) = (root.join("in/a.txt"), root.join("in/new.txt"));
        assert_eq!(write(&rights, &a, "eA==", false), Err(Failed::Exists));
        assert_eq!(text(read(&rights, &a)), "inside");
        write(&rights, &a, "eA==", true).unwrap();
        write(&rights, &new, "eQ==", false).unwrap();
        assert_eq!(
            (text(read(&rights, &a)), text(read(&rights, &new))),
            ("x".into(), "y".into())
        );
        assert_eq!(write(&rights, &new, "not base64", true), Err(Failed::Content));
        assert_eq!(
            write(&rights, &root.join("in/sub"), "eA==", true),
            Err(Failed::NotAFile)
        );
        assert_eq!(move_to(&rights, &new, &a), Err(Failed::Exists));
        move_to(&rights, &new, &root.join("in/sub/new.txt")).unwrap();
        make_folder(&rights, &root.join("in/made")).unwrap();
        let names: Vec<_> = fs::read_dir(root.join("in"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(
            !names.iter().any(|n| n.to_string_lossy().ends_with(".tmp")),
            "{names:?}"
        );
        assert_eq!(
            delete(&rights, &root.join("in")),
            Err(Failed::NotAllowed),
            "the allowed folder itself"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_is_too_large_or_not_a_file_does_not_travel() {
        let (root, rights) = home("large", true);
        let big = fs::File::create(root.join("in/big")).unwrap();
        big.set_len(LARGEST + 1).unwrap();
        assert!(matches!(
            read(&rights, &root.join("in/big")),
            Err(Failed::TooLarge { .. })
        ));
        assert_eq!(read(&rights, &root.join("in/sub")), Err(Failed::NotAFile));
        assert_eq!(read(&rights, &root.join("in/absent")), Err(Failed::Missing));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_search_finds_by_name_and_does_not_follow_links() {
        let (root, rights) = home("find", false);
        fs::write(root.join("in/sub/Invoice March.pdf"), "x").unwrap();
        symlink("..", root.join("in/sub/loop")).unwrap();
        let found = find(&rights, &root.join("in"), "march invoice").unwrap();
        assert_eq!(found.entries.len(), 1);
        assert_eq!(found.entries[0].path, root.join("in/sub/Invoice March.pdf"));
        assert!(!found.more);
        assert!(find(&rights, &root.join("in"), " ").is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
