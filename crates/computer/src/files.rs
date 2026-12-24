//! Files, inside the allowed folders only. Each folder is opened once and everything is reached from it:
//! `cap-std` refuses a path that leaves it, by `..` or by a link, when it is opened and not only before.

use std::io::{self, Read as _, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions};
use uuid::Uuid;

use crate::answer::{Entries, Entry, Failed, Kind};
use crate::reach::{Reach, another_spelling, real, sayable};
use crate::rights::Folder;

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
        match self.rest == Path::new(".") {
            true => self.folder.path.clone(),
            false => self.folder.path.join(&self.rest),
        }
    }

    fn same(&self, other: &Self) -> bool {
        self.folder == other.folder
    }
}

fn open<'a>(reach: &'a Reach, path: &Path) -> Done<(&'a Folder, Dir, PathBuf)> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) || !sayable(path) {
        return Err(Failed::NotAllowed);
    }
    let folder = reach.rights.folder_of(path).ok_or(Failed::NotAllowed)?;
    let rest = path.strip_prefix(&folder.path).map_err(|_| Failed::NotAllowed)?;
    if cfg!(windows) && another_spelling(rest) {
        return Err(Failed::NotAllowed);
    }
    let dir = Dir::open_ambient_dir(&folder.path, ambient_authority())?;
    Ok((folder, dir, rest.to_owned()))
}

/// The path from the folder, as the disk writes it: where capitals do not count, another spelling must not
/// go around what was said of a folder inside. It is checked once more as it is.
fn as_written(reach: &Reach, folder: &Folder, rest: &Path, write: bool) -> Done<PathBuf> {
    let whole = real(&folder.path.join(rest))?;
    reach.check(folder, &whole, write)?;
    let rest = whole.strip_prefix(&folder.path).map_err(|_| Failed::NotAllowed)?;
    Ok(match rest.as_os_str().is_empty() {
        true => PathBuf::from("."),
        false => rest.to_owned(),
    })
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

/// Something that is there. What a link leads to must be in the same allowed folder: the question that was
/// asked was about it.
fn existing<'a>(reach: &'a Reach, path: &Path, write: bool) -> Done<Place<'a>> {
    let (folder, dir, rest) = open(reach, path)?;
    reach.check(folder, path, write)?;
    let rest = match rest.as_os_str().is_empty() {
        true => PathBuf::from("."),
        false => dir.canonicalize(&rest).map_err(|e| left(&dir, &rest, e))?,
    };
    let rest = as_written(reach, folder, &rest, write)?;
    Ok(Place { folder, dir, rest })
}

/// A name in a folder that is there: what it leads to, when it is a link, is not looked at.
fn name_in<'a>(reach: &'a Reach, path: &Path) -> Done<Place<'a>> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(Failed::NotAllowed);
    };
    let (folder, _, rest) = open(reach, path)?;
    reach.check(folder, path, true)?;
    // The allowed folder itself is never moved, deleted or written in the place of.
    if rest.as_os_str().is_empty() {
        return Err(Failed::NotAllowed);
    }
    let mut place = existing(reach, parent, true)?;
    if place.rest == Path::new(".") {
        place.rest.clear();
    }
    place.rest.push(name);
    reach.check(place.folder, &place.whole(), true)?;
    if place
        .dir
        .symlink_metadata(&place.rest)
        .is_ok_and(|m| !m.is_symlink())
    {
        place.rest = as_written(reach, place.folder, &place.rest, true)?;
    }
    Ok(place)
}

/// The same thing is still at the end of a path that is given to the system whole. Someone else who writes in
/// that folder could still be quicker: the threat model says so.
fn still_there(place: &Place<'_>) -> Done<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;

        use cap_std::fs::MetadataExt as _;
        let (there, seen) = (
            std::fs::symlink_metadata(place.whole())?,
            place.dir.symlink_metadata(&place.rest)?,
        );
        if (there.dev(), there.ino()) != (seen.dev(), seen.ino()) {
            return Err(Failed::NotAllowed);
        }
    }
    #[cfg(not(unix))]
    place.dir.symlink_metadata(&place.rest)?;
    Ok(())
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

pub fn list(reach: &Reach, path: &Path) -> Done<Entries> {
    let place = existing(reach, path, false)?;
    let mut entries = Vec::new();
    for found in place.dir.read_dir(&place.rest)? {
        let found = found?;
        let whole = path.join(found.file_name());
        // A name that cannot be said cannot be asked for.
        if !reach.shows(&place.whole().join(found.file_name())) || !sayable(&whole) {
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
pub fn find(reach: &Reach, path: &Path, words: &str, stopped: &AtomicBool) -> Done<Entries> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Err(Failed::Content);
    }
    let place = existing(reach, path, false)?;
    let (mut entries, mut looked, mut more) = (Vec::new(), 0, false);
    let mut todo = vec![(place.rest.clone(), 0)];
    'all: while let Some((folder, depth)) = todo.pop() {
        // One that cannot be opened is left out: the others still count.
        let Ok(inside) = place.dir.read_dir(&folder) else {
            continue;
        };
        for found in inside.flatten() {
            looked += 1;
            if looked > LOOKED_AT || entries.len() == NAMES || stopped.load(Ordering::Relaxed) {
                more = true;
                break 'all;
            }
            let rest = folder.join(found.file_name());
            let Ok(about) = place.dir.symlink_metadata(&rest) else {
                continue;
            };
            let whole = place.folder.path.join(rest.strip_prefix(".").unwrap_or(&rest));
            if !sayable(&whole) || reach.check(place.folder, &whole, false).is_err() {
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
                entries.push(entry(whole, &about));
            }
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Entries { entries, more })
}

/// The whole file, in Base64.
pub fn read(reach: &Reach, path: &Path) -> Done<String> {
    let place = existing(reach, path, false)?;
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

pub fn write(reach: &Reach, path: &Path, content: &str, replace: bool) -> Done<()> {
    let bytes = STANDARD.decode(content).map_err(|_| Failed::Content)?;
    if bytes.len() as u64 > LARGEST {
        return Err(Failed::TooLarge {
            size: bytes.len() as u64,
            limit: LARGEST,
        });
    }
    let mut place = name_in(reach, path)?;
    let before = match place.dir.symlink_metadata(&place.rest) {
        Ok(_) if !replace => return Err(Failed::Exists),
        // What a link leads to is what is replaced, where it is allowed.
        Ok(m) if m.is_symlink() => {
            place = existing(reach, path, true)?;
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
    // What replaces a private file is never open to others, not even while it is written.
    #[cfg(unix)]
    if before.is_some() {
        cap_std::fs::OpenOptionsExt::mode(&mut new, 0o600);
    }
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

pub fn make_folder(reach: &Reach, path: &Path) -> Done<()> {
    let place = name_in(reach, path)?;
    Ok(place.dir.create_dir(&place.rest)?)
}

/// Never over something else.
pub fn move_to(reach: &Reach, from: &Path, to: &Path) -> Done<()> {
    let (from, to) = (name_in(reach, from)?, name_in(reach, to)?);
    let about = from.dir.symlink_metadata(&from.rest)?;
    reach.check_leaves(&from.whole(), about.is_dir())?;
    if to.dir.symlink_metadata(&to.rest).is_ok() {
        return Err(Failed::Exists);
    }
    if from.same(&to) {
        return Ok(from.dir.rename(&from.rest, &from.dir, &to.rest)?);
    }
    Ok(from.dir.rename(&from.rest, &to.dir, &to.rest)?)
}

/// To the bin of the system, from where the person takes it back.
pub fn delete(reach: &Reach, path: &Path) -> Done<()> {
    let place = name_in(reach, path)?;
    let about = place.dir.symlink_metadata(&place.rest)?;
    reach.check_leaves(&place.whole(), about.is_dir())?;
    still_there(&place)?;
    trash::delete(place.whole()).map_err(|e| Failed::System { said: e.to_string() })
}

/// Where a program starts: the real path of an allowed folder.
pub fn start_in(reach: &Reach, path: &Path) -> Done<PathBuf> {
    let place = existing(reach, path, true)?;
    if !place.dir.metadata(&place.rest)?.is_dir() {
        return Err(Failed::NotAFolder);
    }
    if place.rest != Path::new(".") {
        still_there(&place)?;
    }
    Ok(place.whole())
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::*;
    use crate::reach::secret;
    use crate::rights::{Ask, Rights};

    /// `<temporary>/in` is allowed, `<temporary>/out` is not.
    fn home(what: &str, write: bool) -> (PathBuf, Reach) {
        let root = crate::tests::folder(what).canonicalize().unwrap();
        for f in ["in/sub", "out"] {
            fs::create_dir_all(root.join(f)).unwrap();
        }
        fs::write(root.join("in/a.txt"), "inside").unwrap();
        fs::write(root.join("out/b.txt"), "outside").unwrap();
        let mut rights = Rights::default();
        rights.allow_folder(&root.join("in"), write, Ask::App).unwrap();
        let reach = reach_of(rights, &root);
        (root, reach)
    }

    fn reach_of(rights: Rights, root: &Path) -> Reach {
        Reach::on(rights, &root.join("bragnan/computer"), None, vec![])
    }

    /// Nobody stops these searches.
    static GOES: AtomicBool = AtomicBool::new(false);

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
        let (root, reach) = home("inner", true);
        let mut rights = reach.rights;
        fs::write(root.join("in/sub/c.txt"), "asked").unwrap();
        rights
            .allow_folder(&root.join("in/sub"), false, Ask::Here)
            .unwrap();
        let rights = reach_of(rights, &root);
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
            find(&rights, &root.join("in"), "c.txt", &GOES)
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
            find(&rights, &root.join("in"), "config", &GOES)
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

    /// The person's folder is allowed whole, to change, and nothing asks: what an instance that was broken
    /// into would dream of.
    fn whole_home(what: &str, program: Option<&str>) -> (PathBuf, Reach) {
        let root = real(&crate::tests::folder(what)).unwrap();
        for f in [
            ".config/bragnan/computer",
            ".config/google-chrome",
            ".local/share/applications",
            "tools",
            "Documents",
        ] {
            fs::create_dir_all(root.join(f)).unwrap();
        }
        fs::write(root.join(".config/bragnan/computer/rights.json"), "{}").unwrap();
        fs::write(root.join(".config/google-chrome/Cookies"), "x").unwrap();
        fs::write(root.join("mine.json"), "x").unwrap();
        let mut rights = Rights::default();
        rights.allow_folder(&root, true, Ask::Never).unwrap();
        if let Some(program) = program {
            use std::os::unix::fs::PermissionsExt as _;
            let path = root.join(program);
            fs::write(&path, "x").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            rights.allow_program(&path, Ask::Never).unwrap();
        }
        let own = root.join(".config/bragnan/computer");
        let reach = Reach::on(rights, &own, Some(&root), vec![root.join("Documents/path")]);
        (root, reach)
    }

    #[test]
    fn a_folder_that_is_renamed_opens_nothing() {
        let (root, reach) = whole_home("renamed", None);
        let at = |p: &str| root.join(p);
        for (from, to) in [
            (".config", "c"),
            (".config/google-chrome", "chrome"),
            (".config/bragnan", "b"),
            ("mine.json", ".config/bragnan/computer/rights.json"),
            (".local/share", "s"),
            ("mine.json", ".tmux.conf"),
        ] {
            assert_eq!(
                move_to(&reach, &at(from), &at(to)),
                Err(Failed::Kept),
                "{from} to {to}"
            );
        }
        for kept in [".config", ".config/bragnan", ".local"] {
            assert_eq!(delete(&reach, &at(kept)), Err(Failed::Kept), "{kept}");
        }
        for kept in [
            ".config/bragnan/computer/rights.json",
            ".config/google-chrome/Cookies",
            ".config/other/x",
        ] {
            assert_eq!(read(&reach, &at(kept)), Err(Failed::Kept), "{kept}");
            assert_eq!(
                write(&reach, &at(kept), "eA==", true),
                Err(Failed::Kept),
                "{kept}"
            );
        }
        // Without its usual names either: the place counts.
        let own = at("tool/state/own");
        fs::create_dir_all(&own).unwrap();
        fs::write(own.join("rights.json"), "{}").unwrap();
        fs::write(at("tool/state/session.json"), "{}").unwrap();
        let reach = Reach::on(reach.rights, &own, Some(&root), vec![]);
        for kept in ["tool/state/own/rights.json", "tool/state/session.json"] {
            assert_eq!(read(&reach, &at(kept)), Err(Failed::Kept), "{kept}");
        }
        assert_eq!(move_to(&reach, &at("tool"), &at("t")), Err(Failed::Kept));
        assert_eq!(delete(&reach, &at("tool/state")), Err(Failed::Kept));
        // What is only the person's own work goes on.
        move_to(&reach, &at("mine.json"), &at("Documents/mine.json")).unwrap();
        move_to(&reach, &at("Documents"), &at("Papers")).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_settings_of_a_program_open_when_they_are_what_was_chosen() {
        let (root, reach) = whole_home("settings", None);
        let mut rights = reach.rights;
        fs::create_dir_all(root.join(".config/app/themes")).unwrap();
        rights
            .allow_folder(&root.join(".config/app"), true, Ask::Never)
            .unwrap();
        let reach = Reach::on(
            rights,
            &root.join(".config/bragnan/computer"),
            Some(&root),
            vec![],
        );
        write(&reach, &root.join(".config/app/theme.toml"), "eA==", false).unwrap();
        assert_eq!(text(read(&reach, &root.join(".config/app/theme.toml"))), "x");
        assert_eq!(
            delete(&reach, &root.join(".config/app/themes")),
            Err(Failed::Kept),
            "a folder of settings may hold what starts by itself"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_allowed_program_is_never_replaced() {
        let (root, reach) = whole_home("replaced", Some("tools/convert"));
        let program = root.join("tools/convert");
        assert_eq!(write(&reach, &program, "eA==", true), Err(Failed::Kept));
        assert_eq!(move_to(&reach, &program, &root.join("old")), Err(Failed::Kept));
        assert_eq!(
            move_to(&reach, &root.join("tools"), &root.join("old")),
            Err(Failed::Kept)
        );
        assert_eq!(delete(&reach, &root.join("tools")), Err(Failed::Kept));
        assert_eq!(
            write(&reach, &root.join("Documents/path/git"), "eA==", false),
            Err(Failed::Kept),
            "a folder where programs are looked for"
        );
        assert!(read(&reach, &program).is_ok(), "reading it changes nothing");
        // Through a link: neither it nor what it leads to.
        symlink("tools/convert", root.join("link")).unwrap();
        let mut rights = reach.rights;
        rights.take_back(&program);
        rights.allow_program(&root.join("link"), Ask::Never).unwrap();
        let reach = Reach::on(
            rights,
            &root.join(".config/bragnan/computer"),
            Some(&root),
            vec![],
        );
        for path in ["link", "tools/convert"] {
            assert_eq!(
                write(&reach, &root.join(path), "eA==", true),
                Err(Failed::Kept),
                "{path}"
            );
            assert_eq!(delete(&reach, &root.join(path)), Err(Failed::Kept), "{path}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_name_that_cannot_be_shown_is_not_followed() {
        let (root, reach) = home("shown", true);
        let odd = root.join("in/a\nb");
        fs::write(&odd, "x").unwrap();
        assert_eq!(read(&reach, &odd), Err(Failed::NotAllowed));
        assert_eq!(delete(&reach, &odd), Err(Failed::NotAllowed));
        let seen = list(&reach, &root.join("in")).unwrap().entries;
        assert!(!seen.iter().any(|e| e.path == odd), "{seen:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_private_file_stays_private() {
        use std::os::unix::fs::PermissionsExt as _;
        let (root, reach) = home("private", true);
        let a = root.join("in/a.txt");
        fs::set_permissions(&a, fs::Permissions::from_mode(0o600)).unwrap();
        write(&reach, &a, "eA==", true).unwrap();
        assert_eq!(fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o600);
        fs::remove_dir_all(root).unwrap();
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
        let found = find(&rights, &root.join("in"), "march invoice", &GOES).unwrap();
        assert_eq!(found.entries.len(), 1);
        assert_eq!(found.entries[0].path, root.join("in/sub/Invoice March.pdf"));
        assert!(!found.more);
        assert!(find(&rights, &root.join("in"), " ", &GOES).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
