//! A file sent to a terminal of the machine (ADR-0284): it lands in the folder the terminal is in, as if the person who has the
//! shell had copied it there. It never has more rights than they do, and never takes the place of another file.

use std::process::Stdio;
use std::time::Duration;

use axum::body::Bytes;
use futures_util::{Stream, StreamExt as _};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt as _;

use crate::native::as_it_is;

/// The largest one.
pub const MOST_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Nothing more comes of it.
const SILENT: Duration = Duration::from_secs(60);
/// To put it in its place once all of it came.
const LAST: Duration = Duration::from_secs(60);
/// The longest name a folder takes, less what makes it another one.
const NAME: usize = 200;

/// Where it should land.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerTerminalPlace)]
pub enum Place {
    /// The folder the terminal is in; the home of its person when they cannot write there.
    #[default]
    Here,
    /// A folder of its own among the temporary ones: for a picture that was pasted to show it to a program.
    Apart,
}

/// Where it landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = ServerTerminalLanded)]
pub enum Landed {
    Here,
    /// The person who has the shell cannot write in its folder.
    Home,
    Apart,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Received {
    pub path: String,
    pub landed: Landed,
}

/// Why it is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lost {
    TooLarge,
    /// It would fill the disk.
    NoRoom,
    /// Nowhere to write, neither here nor at home.
    NoFolder,
    /// All of it did not come.
    Cut,
    Failed,
}

/// Runs a script on the machine with words of its own, and gives it the file to read.
#[derive(Debug, Clone)]
pub struct Reach {
    pub program: String,
    /// What comes before the script.
    pub args: Vec<String>,
    /// The first process of the terminal, as the machine counts them.
    pub first: u32,
    /// It is `systemd-run` that gives the words: a dollar of the script, or of a name, is not a variable for it.
    pub by_systemd: bool,
}

/// `$1` the folder of the install, `$2` the first process of the terminal, `$3` the name, `$4` its bytes, `$5` where, `$6` a word
/// of its own.
///
/// The folder is the one of the program in front of the terminal: the shell when it waits for a command. What is written is written
/// by the person who has the shell, under another name until all of it is there.
const RECEIVE: &str = r#"
who=$(stat -c %U "$1" 2>/dev/null)
export name="$3" size="$4" id="$6"
as() {
  if [ "$(id -u)" = 0 ]; then su "$who" -s /bin/sh -c "$1"; else sh -c "$1"; fi
}
look() {
  { read -r line < "/proc/$1/stat"; } 2>/dev/null || return 1
  line=${line##*) }
  set -- $line
  parent=$2 front=$6
}
below() {
  for d in /proc/[0-9]*; do
    if look "${d#/proc/}" && [ "$parent" = "$1" ]; then found=${d#/proc/}; return 0; fi
  done
  return 1
}
p=$2
while { read -r program < "/proc/$p/comm"; } 2>/dev/null; do
  case "$program" in nsenter | script | su) ;; *) break ;; esac
  below "$p" || break
  p=$found
done
front=
look "$p"
folder=$(readlink "/proc/$front/cwd" 2>/dev/null || readlink "/proc/$p/cwd" 2>/dev/null)
export folder
writes='cd -- "$folder" 2>/dev/null && [ -w . ]'
if [ "$5" = apart ]; then
  landed=apart
  folder=$(as 'mktemp -d /tmp/bragnan-file-XXXXXXXX') || exit 5
elif [ -n "$folder" ] && as "$writes"; then
  landed=here
else
  landed=home
  folder=$(as 'cd && pwd -P') && as "$writes" || exit 5
fi
free=$(df -Pk -- "$folder" 2>/dev/null | tail -n 1)
free=$(set -f; set -- ${free%%\%*}; [ $# -gt 2 ] && shift $(($# - 2)) && echo "$1")
case "$free" in
  "" | *[!0-9]*) ;;
  *) [ "$free" -gt $((size / 1024 + 524288)) ] || exit 4 ;;
esac
path=$(as '
  cd -- "$folder" || exit 5
  set -C
  umask 022
  part=.bragnan-$id.part
  trap "rm -f -- \"\$part\"" EXIT
  cat > "$part" || exit 6
  [ "$(wc -c < "$part")" -eq "$size" ] || exit 3
  case "$name" in ?*.*) base=${name%.*} end=.${name##*.} ;; *) base=$name end= ;; esac
  n=0 final=$name
  until [ ! -e "$final" ] && [ ! -L "$final" ] && true 2>/dev/null > "$final"; do
    n=$((n + 1)) final=$base-$n$end
    [ "$n" -lt 1000 ] || exit 5
  done
  mv -f -- "$part" "$final" || exit 6
  printf %s "${PWD%/}/$final"
') || exit $?
printf '%s\n%s' "$landed" "$path"
"#;

/// The last part of a name, without what a folder or a screen would take for something else.
fn plain(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut out = String::new();
    for c in last.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > NAME {
            break;
        }
        out.push(c);
    }
    // One that begins with a dash is an option for most programs.
    let out = out.trim().trim_start_matches('-');
    match out {
        "" | "." | ".." => "file".into(),
        o => o.into(),
    }
}

/// Writes what `body` gives, `size` bytes in all. `coming` is called at each part: somebody is there.
pub async fn receive<E>(
    reach: &Reach,
    install: &str,
    (name, size, place): (&str, u64, Place),
    body: impl Stream<Item = Result<Bytes, E>>,
    coming: impl Fn(),
) -> Result<Received, Lost> {
    if size > MOST_BYTES {
        return Err(Lost::TooLarge);
    }
    let failed = |e: &dyn std::fmt::Display| {
        tracing::error!(error = %e, "a file sent to a terminal could not be written");
        Lost::Failed
    };
    let mut words = vec![
        "-c".to_owned(),
        RECEIVE.into(),
        "receive".into(),
        install.into(),
        reach.first.to_string(),
        plain(name),
        size.to_string(),
        if place == Place::Apart { "apart" } else { "here" }.into(),
        uuid::Uuid::now_v7().simple().to_string(),
    ];
    if reach.by_systemd {
        words = words.iter().map(|w| as_it_is(w)).collect();
    }
    let mut child = tokio::process::Command::new(&reach.program)
        .args(&reach.args)
        .args(words)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| failed(&e))?;
    let mut into = child.stdin.take().ok_or(Lost::Failed)?;
    let mut left = size;
    let mut body = std::pin::pin!(body);
    while left > 0 {
        let Ok(Some(Ok(part))) = tokio::time::timeout(SILENT, body.next()).await else {
            break;
        };
        let part = &part[..part.len().min(usize::try_from(left).unwrap_or(usize::MAX))];
        // It ended before the last byte: its status says why.
        match tokio::time::timeout(SILENT, into.write_all(part)).await {
            Ok(Ok(())) => {}
            _ => break,
        }
        left -= part.len() as u64;
        coming();
    }
    let _ = into.shutdown().await;
    drop(into);
    let done = tokio::time::timeout(LAST, child.wait_with_output())
        .await
        .map_err(|e| failed(&e))?
        .map_err(|e| failed(&e))?;
    match done.status.code() {
        Some(0) => {}
        Some(3) => return Err(Lost::Cut),
        Some(4) => return Err(Lost::NoRoom),
        Some(5) => return Err(Lost::NoFolder),
        _ => return Err(failed(&done.status)),
    }
    let said = String::from_utf8_lossy(&done.stdout);
    let (landed, path) = said.split_once('\n').ok_or(Lost::Failed)?;
    Ok(Received {
        path: path.to_owned(),
        landed: match landed {
            "here" => Landed::Here,
            "home" => Landed::Home,
            _ => Landed::Apart,
        },
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::convert::Infallible;
    use std::path::{Path, PathBuf};

    use super::*;

    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("bragnan-received-{}", uuid::Uuid::now_v7()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir.canonicalize().unwrap())
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// A program whose folder is `dir`, in place of the terminal.
    fn program(dir: &Path) -> (tokio::process::Child, Reach) {
        let child = tokio::process::Command::new("sleep")
            .arg("60")
            .current_dir(dir)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let reach = Reach {
            program: "/bin/sh".into(),
            args: Vec::new(),
            first: child.id().unwrap(),
            by_systemd: false,
        };
        (child, reach)
    }

    async fn send(reach: &Reach, dir: &Path, name: &str, size: u64, text: &str) -> Result<Received, Lost> {
        let parts: Vec<Result<Bytes, Infallible>> = text
            .as_bytes()
            .chunks(3)
            .map(|c| Ok(Bytes::copy_from_slice(c)))
            .collect();
        let body = futures_util::stream::iter(parts);
        receive(
            reach,
            &dir.to_string_lossy(),
            (name, size, Place::Here),
            body,
            || {},
        )
        .await
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }

    #[tokio::test]
    async fn it_lands_where_the_terminal_is_and_replaces_nothing() {
        let folder = Folder::new();
        let dir = folder.0.join("it's a $(folder)");
        std::fs::create_dir(&dir).unwrap();
        let (_program, reach) = program(&dir);
        for expected in ["my notes.txt", "my notes-1.txt", "my notes-2.txt"] {
            let got = send(&reach, &dir, "my notes.txt", 5, "hello").await.unwrap();
            assert_eq!(got.landed, Landed::Here);
            assert_eq!(got.path, dir.join(expected).to_string_lossy());
            assert_eq!(std::fs::read_to_string(&got.path).unwrap(), "hello");
        }
        // A link that leads nowhere is somebody's too.
        std::os::unix::fs::symlink("/nowhere/at/all", dir.join("link")).unwrap();
        let got = send(&reach, &dir, "link", 2, "ok").await.unwrap();
        assert_eq!(got.path, dir.join("link-1").to_string_lossy());
        let got = send(&reach, &dir, "$(touch run); `id`", 0, "").await.unwrap();
        assert_eq!(got.path, dir.join("$(touch run); `id`").to_string_lossy());
        assert!(!dir.join("run").exists());
    }

    #[tokio::test]
    async fn one_that_did_not_come_whole_leaves_nothing() {
        let folder = Folder::new();
        let (_program, reach) = program(&folder.0);
        assert_eq!(
            send(&reach, &folder.0, "a.bin", 10, "hello").await,
            Err(Lost::Cut)
        );
        assert!(names(&folder.0).is_empty(), "{:?}", names(&folder.0));
        assert_eq!(
            send(&reach, &folder.0, "a.bin", MOST_BYTES + 1, "").await,
            Err(Lost::TooLarge)
        );
        // More than what was said is not written.
        send(&reach, &folder.0, "a.bin", 2, "hello").await.unwrap();
        assert_eq!(std::fs::read_to_string(folder.0.join("a.bin")).unwrap(), "he");
    }

    #[test]
    fn a_name_is_only_a_name() {
        for (given, kept) in [
            ("photo.png", "photo.png"),
            ("../../etc/passwd", "passwd"),
            (r"C:\Users\ada\été.txt", "été.txt"),
            ("..", "file"),
            ("a/", "file"),
            ("-rf", "rf"),
            ("a\u{1b}[201~\nb", "a[201~b"),
        ] {
            assert_eq!(plain(given), kept);
        }
        assert!(plain(&"é".repeat(300)).len() <= NAME);
    }
}
