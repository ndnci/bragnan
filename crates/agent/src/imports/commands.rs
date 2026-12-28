// Names of programs, files and flags of the old servers. cspell:ignore clawdbot moltbot jlist nostream iregex xdev gshadow mybot okdir
//! What a command does on the person's old server (ADR-0181), decided by the code and never by the model.
//!
//! A command is a program and its arguments, one by one: there is no shell to put one command inside
//! another. Three kinds of them:
//!
//! - [`Kind::Look`]: it only reads. A closed list of programs, with the options that keep them reading;
//! - [`Kind::Light`]: it is undone as easily as it was done, and it is about the old assistant alone: pausing it,
//!   starting it again, its own export, a folder, a copy that replaces nothing;
//! - [`Kind::Other`]: everything else, what is not known included. Always shown whole, always asked.

/// What a command does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Look,
    Light,
    Other,
}

/// Arguments of one command, at most.
pub const MAX_WORDS: usize = 40;
/// Characters of a command, at most: a person has to read it.
pub const MAX_CHARS: usize = 2_000;

/// The assistants whose own program is known, by the name of its command.
const ASSISTANTS: [&str; 9] = [
    "openclaw", "clawdbot", "moltbot", "hermes", "nanobot", "zeroclaw", "nullclaw", "picoclaw", "nanoclaw",
];

/// Where a program is when it comes with the system: elsewhere, a name proves nothing.
const SYSTEM: [&str; 7] = [
    "/bin/",
    "/usr/bin/",
    "/usr/local/bin/",
    "/sbin/",
    "/usr/sbin/",
    "/usr/local/sbin/",
    "/opt/homebrew/bin/",
];

/// Why a command cannot be sent at all: nothing a person could answer about.
pub fn malformed(command: &[String]) -> Option<&'static str> {
    if command.is_empty() || command[0].trim().is_empty() {
        return Some("The command is empty.");
    }
    if command.len() > MAX_WORDS || command.iter().map(|w| w.chars().count() + 1).sum::<usize>() > MAX_CHARS {
        return Some("The command is too long: use several shorter ones.");
    }
    // A line break or a character that shows nothing would make it look like another command.
    if command.iter().any(|w| bragnan_computer::said::on_a_line(w) != *w) {
        return Some("The command holds a line break or a character that cannot be seen.");
    }
    None
}

/// The name of the program, when it is one of the system or found by the server itself.
fn program(word: &str) -> Option<&str> {
    if !word.contains('/') {
        return Some(word);
    }
    SYSTEM
        .iter()
        .find_map(|d| word.strip_prefix(d))
        .filter(|name| !name.contains('/'))
}

/// What `command` does. `with_input`: something is written to it. `names`: what the old assistant is called there,
/// besides the known ones.
pub fn kind(command: &[String], with_input: bool, names: &[String]) -> Kind {
    let words: Vec<&str> = command.iter().map(String::as_str).collect();
    let (words, as_root) = match words.as_slice() {
        ["sudo", "-n", rest @ ..] | ["sudo", rest @ ..] => (rest, true),
        all => (all, false),
    };
    let Some((first, args)) = words.split_first() else {
        return Kind::Other;
    };
    let Some(name) = program(first) else {
        return Kind::Other;
    };
    if with_input {
        return Kind::Other;
    }
    if looks(name, args) {
        return match (as_root, name) {
            (false, _) => Kind::Look,
            // An account that has to ask for its rights to reach Docker is one that has them.
            (true, "docker" | "podman") => Kind::Light,
            // What only the administrator of the server may read was not given with the account.
            (true, _) => Kind::Other,
        };
    }
    if light(name, args, names) {
        Kind::Light
    } else {
        Kind::Other
    }
}

/// Every option is one of `known`, by its name (`--since=yesterday`), or a short one with its value (`-n50`).
fn only(args: &[&str], known: &[&str]) -> bool {
    args.iter()
        .filter(|a| a.starts_with('-') && a.len() > 1)
        .all(|a| {
            let name = a.split_once('=').map_or(*a, |(n, _)| n);
            known.contains(&name)
                || (!a.starts_with("--")
                    && a.get(..2).is_some_and(|short| {
                        known.contains(&short) && a[2..].bytes().all(|b| b.is_ascii_digit())
                    }))
        })
}

/// The words that are not options.
fn plain<'a>(args: &'a [&'a str]) -> impl Iterator<Item = &'a str> {
    args.iter().copied().filter(|a| !a.starts_with('-'))
}

fn looks(name: &str, args: &[&str]) -> bool {
    match name {
        "ls" | "stat" | "du" | "df" | "wc" | "head" | "cat" | "uname" | "whoami" | "id" | "uptime" | "ps"
        | "pgrep" | "which" | "realpath" | "readlink" | "sha256sum" | "md5sum" | "free" | "nproc"
        | "sw_vers" | "lsb_release" | "grep" => true,
        // It would never end.
        "tail" => !args.iter().any(|a| {
            a.starts_with("--f") || a.starts_with("--retry") || short_has(a, 'f') || short_has(a, 'F')
        }),
        "file" => !args.iter().any(|a| *a == "--compile" || short_has(a, 'C')),
        "date" => args
            .iter()
            .all(|a| a.starts_with('+') || matches!(*a, "-u" | "--utc" | "-R" | "-I")),
        "hostname" => args.is_empty() || matches!(args, ["-f" | "-I" | "-s"]),
        "crontab" => matches!(args, ["-l"]),
        "find" => find(args),
        "journalctl" => only(
            args,
            &[
                "-u",
                "--unit",
                "--user-unit",
                "--user",
                "--system",
                "-n",
                "--lines",
                "--no-pager",
                "--since",
                "--until",
                "-p",
                "--priority",
                "-o",
                "--output",
                "-r",
                "--reverse",
                "-b",
                "--boot",
                "-q",
                "--quiet",
                "-g",
                "--grep",
                "-t",
                "--identifier",
            ],
        ),
        "systemctl" => {
            only(
                args,
                &[
                    "--user",
                    "--system",
                    "--no-pager",
                    "--all",
                    "-a",
                    "--full",
                    "-l",
                    "--type",
                    "-t",
                    "--state",
                    "--plain",
                    "--no-legend",
                    "-n",
                    "--lines",
                    "-p",
                    "--property",
                    "--value",
                ],
            ) && plain(args).next().is_some_and(|verb| {
                [
                    "status",
                    "list-units",
                    "list-unit-files",
                    "list-timers",
                    "cat",
                    "show",
                    "is-active",
                    "is-enabled",
                    "is-failed",
                ]
                .contains(&verb)
            })
        }
        // Looking inside a container is looking: the same programs, with the same options.
        "docker" | "podman" if args.first() == Some(&"exec") => match args {
            [_, container, inside, rest @ ..] => {
                container_name(container)
                    && program(inside).is_some_and(|p| !matches!(p, "docker" | "podman") && looks(p, rest))
            }
            _ => false,
        },
        "docker" | "podman" => match args {
            [
                "ps" | "images" | "inspect" | "version" | "info" | "port" | "top",
                ..,
            ] => true,
            ["logs", rest @ ..] | ["container", "logs", rest @ ..] => !follows(rest),
            [
                "container" | "volume" | "network" | "image",
                "ls" | "list" | "inspect",
                ..,
            ] => true,
            ["compose", rest @ ..] => match compose(rest) {
                Some((["ps" | "ls" | "images" | "version" | "top", ..], _)) => true,
                Some((["logs", rest @ ..], _)) => !follows(rest),
                _ => false,
            },
            _ => false,
        },
        "pm2" => match args {
            [
                "ls" | "list" | "status" | "jlist" | "describe" | "show" | "info",
                ..,
            ] => true,
            ["logs", rest @ ..] => rest.contains(&"--nostream"),
            _ => false,
        },
        "launchctl" => matches!(args, ["list", ..] | ["print", ..]),
        assistant if ASSISTANTS.contains(&assistant) => match args {
            ["--version" | "-V" | "version" | "status" | "--help"] => true,
            [
                "cron" | "channels" | "skills" | "agents" | "sessions" | "plugins",
                "list" | "status",
            ] => true,
            [.., "--help"] => args.len() <= 3,
            _ => false,
        },
        _ => false,
    }
}

/// A name Docker gives, never an option or a path.
pub fn container_name(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= 200
        && word.starts_with(|c: char| c.is_ascii_alphanumeric())
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// A short option, alone or among others (`-af`).
fn short_has(arg: &str, c: char) -> bool {
    arg.starts_with('-') && !arg.starts_with("--") && arg.contains(c)
}

fn follows(args: &[&str]) -> bool {
    args.iter()
        .any(|a| a.starts_with("--follow") || short_has(a, 'f'))
}

/// What `docker compose` is asked, after the file and the name of the project.
fn compose<'a>(args: &'a [&'a str]) -> Option<(&'a [&'a str], Vec<&'a str>)> {
    let mut rest = args;
    let mut about = Vec::new();
    while let [option, value, after @ ..] = rest {
        if !matches!(*option, "-f" | "--file" | "-p" | "--project-name") {
            break;
        }
        about.push(*value);
        rest = after;
    }
    (!rest.first()?.starts_with('-')).then_some((rest, about))
}

/// `find` reads, unless it is told to run, delete or write something.
fn find(args: &[&str]) -> bool {
    const TESTS: [&str; 33] = [
        "-name",
        "-iname",
        "-path",
        "-ipath",
        "-regex",
        "-iregex",
        "-type",
        "-size",
        "-mtime",
        "-mmin",
        "-newer",
        "-maxdepth",
        "-mindepth",
        "-depth",
        "-not",
        "-a",
        "-and",
        "-o",
        "-or",
        "-print",
        "-print0",
        "-printf",
        "-ls",
        "-empty",
        "-user",
        "-group",
        "-perm",
        "-prune",
        "-xdev",
        "-mount",
        "-L",
        "-H",
        "-P",
    ];
    args.iter()
        .filter(|a| a.starts_with('-') && a.len() > 1)
        .all(|a| TESTS.contains(a) || a[1..].bytes().all(|b| b.is_ascii_digit()))
}

/// Whether a word is about the old assistant.
fn about_it(word: &str, names: &[String]) -> bool {
    let word = word.to_ascii_lowercase();
    ASSISTANTS.iter().any(|a| word.contains(a))
        || names.iter().any(|n| n.len() >= 4 && word.contains(n.as_str()))
}

/// The words are all about the old assistant, and there is at least one.
fn all_about_it<'a>(words: impl Iterator<Item = &'a str>, names: &[String]) -> bool {
    let mut any = false;
    for w in words {
        any = true;
        // A name, never a file: a service can also be started from one.
        if w.contains('/') || !about_it(w, names) {
            return false;
        }
    }
    any
}

fn light(name: &str, args: &[&str], names: &[String]) -> bool {
    const ON_AND_OFF: [&str; 7] = [
        "stop", "start", "restart", "pause", "unpause", "enable", "disable",
    ];
    match name {
        "mkdir" => only(args, &["-p", "--parents"]) && plain(args).next().is_some(),
        // A copy that replaces nothing, put where nothing would start it.
        "cp" => {
            only(
                args,
                &["-n", "--no-clobber", "-r", "-R", "-a", "--recursive", "--archive"],
            ) && args.iter().any(|a| matches!(*a, "-n" | "--no-clobber"))
                && plain(args).count() == 2
                && plain(args).last().is_some_and(put_aside)
        }
        "systemctl" => {
            let mut words = plain(args);
            only(args, &["--user", "--system", "--now", "--no-pager"])
                && words.next().is_some_and(|verb| ON_AND_OFF.contains(&verb))
                && all_about_it(words, names)
        }
        "service" => matches!(args, [unit, "stop" | "start" | "restart"] if about_it(unit, names)),
        "docker" | "podman" => match args {
            ["container", verb, rest @ ..] | [verb, rest @ ..] if ON_AND_OFF[..5].contains(verb) => {
                only(rest, &["-t", "--time"]) && all_about_it(plain(rest), names)
            }
            ["compose", rest @ ..] => match compose(rest) {
                Some(([verb, services @ ..], about)) => {
                    ON_AND_OFF[..5].contains(verb)
                        && only(services, &[])
                        && about.iter().any(|a| about_it(a, names))
                }
                _ => false,
            },
            _ => false,
        },
        "pm2" => match args {
            ["stop" | "start" | "restart", rest @ ..] => {
                only(rest, &[])
                    // `pm2 start` takes a file as well as a name.
                    && !rest.iter().any(|w| w.contains('.'))
                    && all_about_it(rest.iter().copied(), names)
            }
            _ => false,
        },
        assistant if ASSISTANTS.contains(&assistant) => own(args),
        _ => false,
    }
}

/// The old assistant's own program: on, off, or its export, in the few words this takes. Everything else it can be
/// told asks, an option that names a file included: its program can also write, send and call.
fn own(args: &[&str]) -> bool {
    const PARTS: [&str; 5] = ["gateway", "daemon", "service", "cron", "channels"];
    const ON_AND_OFF: [&str; 7] = ["stop", "start", "restart", "pause", "resume", "enable", "disable"];
    match args {
        ["export" | "backup" | "dump"] | ["backup", "create"] => true,
        [verb] | [_, verb] if !ON_AND_OFF.contains(verb) => false,
        [_] => true,
        [part, _] => PARTS.contains(part),
        // One automation, by its number or its name.
        ["cron", "pause" | "resume" | "enable" | "disable", which] => !which.starts_with('-'),
        _ => false,
    }
}

/// A place for a copy: a folder named as one, in the home directory or among the temporary files, and nothing hidden
/// on the way, where a file could be started by itself.
fn put_aside(to: &str) -> bool {
    let to = to
        .strip_prefix("~/")
        .or_else(|| to.strip_prefix("/tmp/"))
        .unwrap_or(to);
    let first = to.split('/').next().unwrap_or("");
    !to.starts_with('/')
        && !to.split('/').any(|part| part.starts_with('.'))
        && ["backup", "bragnan"].iter().any(|n| first.contains(n))
}

/// A file that holds keys or passwords, among what a command names: it is never read here. It travels in the
/// archive, encrypted, and the person ticks what they want of it.
pub fn holds_keys(command: &[String]) -> Option<&str> {
    command.iter().skip(1).map(String::as_str).find(|word| {
        // An option may carry the file (`--file=.env`).
        let word = word
            .split_once('=')
            .map_or(*word, |(_, v)| v)
            .to_ascii_lowercase();
        let last = word
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_owned();
        let named = |list: &[&str]| list.iter().any(|n| last == *n);
        last == ".env"
            || last.starts_with(".env.")
            || last.ends_with(".env")
            || [".pem", ".key", ".p12", ".pfx", ".kdbx", ".ppk"]
                .iter()
                .any(|e| last.ends_with(e))
            || last.starts_with("id_rsa")
            || last.starts_with("id_ed25519")
            || last.starts_with("id_ecdsa")
            || last.contains("credential")
            || last.contains("secret")
            || last.contains("password")
            || last.contains("token")
            || named(&[
                "auth.json",
                "auth-profiles.json",
                "shadow",
                "gshadow",
                ".netrc",
                ".pgpass",
                ".npmrc",
                "environ",
            ])
            || word
                .split('/')
                .any(|part| matches!(part, ".ssh" | ".gnupg" | ".aws" | "keyrings"))
    })
}

/// A search through a whole folder passes over the files that hold keys.
const PASSED_OVER: [&str; 9] = [
    ".env*",
    "*.env",
    "*.pem",
    "*.key",
    "id_*",
    "*credential*",
    "*secret*",
    "auth*.json",
    ".netrc",
];

/// The line sent to the server: each word quoted, so that its shell adds nothing to what was shown. `~` at the start
/// of a word is the home directory. It is run by `sh`, whatever shell the account has, and stopped there after
/// `seconds`, even when the connection is lost.
pub fn line(command: &[String], seconds: u64) -> String {
    let mut words: Vec<String> = command.iter().map(|w| quoted(w)).collect();
    if command[0].rsplit('/').next() == Some("grep") {
        for (at, name) in PASSED_OVER.iter().enumerate() {
            words.insert(1 + at, format!("--exclude={}", quoted(name)));
        }
    }
    // An account opened by a key alone does not have the folders where an assistant installs its program.
    let script = format!(
        "export LC_ALL=C PATH=\"$PATH:/usr/local/bin:/opt/homebrew/bin:$HOME/.local/bin\"; \
         if command -v timeout >/dev/null 2>&1; then exec timeout -k 5 {seconds} {command}; fi; exec {command}",
        command = words.join(" ")
    );
    format!("exec sh -c '{}'", script.replace('\'', r"'\''"))
}

/// The command as a person reads it.
pub fn shown(command: &[String]) -> String {
    command.iter().map(|w| quoted(w)).collect::<Vec<_>>().join(" ")
}

fn quoted(word: &str) -> String {
    let safe = |w: &str| {
        !w.is_empty()
            && w.chars().all(|c| {
                c.is_ascii_alphanumeric()
                    || matches!(c, '.' | '_' | '-' | '/' | ':' | '=' | ',' | '+' | '@' | '%')
            })
    };
    let whole = |w: &str| {
        if safe(w) {
            w.to_owned()
        } else {
            format!("'{}'", w.replace('\'', r"'\''"))
        }
    };
    match word.strip_prefix("~/") {
        Some("") => "~/".to_owned(),
        Some(rest) => format!("~/{}", whole(rest)),
        None if word == "~" => word.to_owned(),
        None => whole(word),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    fn of(line: &str) -> Kind {
        kind(&words(line), false, &["mybot".to_owned()])
    }

    #[test]
    fn looking_is_a_closed_list() {
        for looks in [
            "ls -la ~/.openclaw",
            "/usr/bin/ls /srv",
            "cat ~/.openclaw/workspace/SOUL.md",
            "head -n50 notes.md",
            "find ~/.hermes -maxdepth 3 -name *.md -size +1",
            "grep -rn cron ~/.openclaw",
            "crontab -l",
            "systemctl --user list-units --type=service --no-pager",
            "systemctl status openclaw",
            "journalctl --user -u openclaw -n50 --no-pager",
            "docker ps -a",
            "docker compose -f /srv/bot/compose.yml ps",
            "docker logs --tail 50 hermes",
            "docker exec hermes ls -la /opt/data",
            "docker exec hermes cat /opt/data/cron/jobs.json",
            "openclaw --version",
            "openclaw cron list",
            "date +%Z",
            "ps aux",
        ] {
            assert_eq!(of(looks), Kind::Look, "{looks}");
        }
    }

    #[test]
    fn what_only_looks_like_looking_asks() {
        for asks in [
            "find / -name x -delete",
            "find . -exec rm {} ;",
            "find . -fprintf /etc/passwd x",
            "find . -okdir sh ;",
            "tail -f /var/log/syslog",
            "crontab -r",
            "crontab -e",
            "crontab mine",
            "date -s 2020-01-01",
            "date 010100002020",
            "hostname other",
            "systemctl -H other@server status",
            "systemctl daemon-reload",
            "journalctl --vacuum-time=1s",
            "docker -H tcp://other ps",
            "docker exec bot sh",
            "docker exec -it bot ls",
            "docker exec bot rm -r /opt/data",
            "docker exec bot docker ps",
            "docker exec bot tail -f /var/log/x",
            "sudo cat /etc/hosts",
            "docker run alpine",
            "docker rm hermes",
            "docker compose down -v",
            "docker logs -f hermes",
            "file -C -m x",
            "sh -c ls",
            "bash x.sh",
            "env ls",
            "xargs rm",
            "python3 -c print(1)",
            "./ls",
            "/tmp/ls",
            "/usr/bin/../../tmp/ls",
            "sudo cat /etc/hosts",
            "sudo -u other ls",
            "curl https://example.com",
            "scp a b:",
            "rm -rf ~",
            "openclaw config get gateway",
            "openclaw run --help --now x",
            "",
        ] {
            assert_eq!(of(asks), Kind::Other, "{asks}");
        }
        // The same program is not looking any more once something is written to it.
        assert_eq!(kind(&words("cat"), true, &[]), Kind::Other);
    }

    #[test]
    fn what_is_light_is_about_the_old_assistant_alone() {
        for light in [
            "systemctl --user stop openclaw-gateway",
            "sudo systemctl disable --now hermes.service",
            "sudo -n systemctl start mybot",
            "docker stop -t5 hermes",
            "sudo -n docker ps",
            "sudo -n docker exec hermes ls /opt/data",
            "docker compose -f /srv/openclaw/compose.yml stop",
            "pm2 restart nanobot",
            "openclaw gateway stop",
            "openclaw cron disable 3",
            "hermes export",
            "openclaw backup create",
            "mkdir -p ~/before-bragnan",
            "cp -a -n ~/.openclaw ~/before-bragnan",
        ] {
            assert_eq!(of(light), Kind::Light, "{light}");
        }
        for asks in [
            "systemctl stop sshd",
            "systemctl stop openclaw sshd",
            "systemctl stop",
            "systemctl mask openclaw",
            "docker stop postgres",
            "docker compose stop",
            "docker compose -f /srv/shop/compose.yml stop",
            "pm2 stop all",
            "pm2 delete nanobot",
            "openclaw reset --backup",
            "openclaw export --force",
            "openclaw message send export",
            "openclaw gateway call config.apply stop",
            "openclaw gateway install",
            "openclaw backup create --output /etc/x",
            "hermes send stop",
            "systemctl --user enable /tmp/openclaw.service",
            "pm2 start openclaw.js",
            "pm2 start /tmp/openclaw",
            "cp -n x ~/.config/autostart/openclaw.desktop",
            "cp -n x .",
            "cp -n x ~/backup/../.bashrc",
            "cp -n x /etc/cron.d/backup",
            "cp -n x y ~/backup",
            "cp -a ~/.openclaw /etc",
            "mv a b",
            "tee x",
        ] {
            assert_eq!(of(asks), Kind::Other, "{asks}");
        }
    }

    #[test]
    fn a_file_of_keys_is_never_read() {
        for keys in [
            "cat ~/.openclaw/.env",
            "cat .env.local",
            "head /srv/bot/prod.env",
            "grep -f=.env x",
            "cat ~/.ssh/config",
            "ls ~/.ssh/",
            "cat /etc/shadow",
            "cat ~/.claude/.credentials.json",
            "cat ~/.openclaw/agents/main/agent/auth-profiles.json",
            "cat server.PEM",
            "cat /proc/self/environ",
        ] {
            assert!(holds_keys(&words(keys)).is_some(), "{keys}");
        }
        for fine in [
            "cat ~/.openclaw/openclaw.json",
            "ls ~/.openclaw",
            "cat environment.md",
        ] {
            assert_eq!(holds_keys(&words(fine)), None, "{fine}");
        }
    }

    #[test]
    fn a_word_never_becomes_two_nor_another_command() {
        let of = |ws: &[&str]| shown(&ws.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>());
        assert_eq!(of(&["ls", "a b"]), "ls 'a b'");
        assert_eq!(of(&["ls", "; rm -rf ~"]), "ls '; rm -rf ~'");
        assert_eq!(of(&["ls", "$(id)", "`id`", "*"]), "ls '$(id)' '`id`' '*'");
        assert_eq!(of(&["ls", "it's"]), r"ls 'it'\''s'");
        assert_eq!(of(&["ls", "~/a b/$x"]), "ls ~/'a b/$x'");
        assert_eq!(of(&["ls", "~root"]), "ls '~root'");
        assert_eq!(of(&["ls", ""]), "ls ''");
        let sent = line(&words("grep -rn cron /srv"), 60);
        assert!(
            sent.starts_with("exec sh -c '")
                && sent.contains(r"timeout -k 5 60 grep --exclude='\''.env*'\'' ")
                && sent.ends_with(" -rn cron /srv'"),
            "{sent}"
        );
    }

    #[test]
    fn what_a_person_could_not_read_is_not_sent() {
        assert!(malformed(&[]).is_some());
        assert!(malformed(&words("ls a\nb")).is_some());
        assert!(malformed(&["ls".into(), "a\u{202e}b".into()]).is_some());
        assert!(malformed(&vec!["x".to_owned(); MAX_WORDS + 1]).is_some());
        assert!(malformed(&words("ls -la")).is_none());
    }
}
