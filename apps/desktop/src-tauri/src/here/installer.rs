//! The installer of every Bragnan (deploy/install/install.sh), which the app carries: what it is given, and what it says.

use super::Choices;

/// Its placeholders are filled in as those of a release are (scripts/fill-template.sh).
pub fn filled() -> String {
    let repository = option_env!("BRAGNAN_REPOSITORY_URL").unwrap_or("https://github.com/ndnci/bragnan");
    let docs = option_env!("BRAGNAN_DOCS_URL").unwrap_or("https://docs.bragnan.com");
    let owner = repository.rsplit('/').nth(1).unwrap_or_default().to_lowercase();
    include_str!("../../../../../deploy/install/install.sh")
        // A checkout made on Windows may have its line ends.
        .replace("\r\n", "\n")
        .replace("@VERSION@", env!("CARGO_PKG_VERSION"))
        .replace("@RELEASE_BASE@", &format!("{repository}/releases/download"))
        .replace("@IMAGE_PREFIX@", &format!("ghcr.io/{owner}"))
        .replace("@DOCS_URL@", docs)
}

pub fn args(choices: Choices, port: u16) -> Vec<String> {
    let yes_no = |name: &str, yes: bool| format!("--{}{name}", if yes { "" } else { "no-" });
    let mut all = vec![
        "install".to_owned(),
        "--yes".to_owned(),
        "--progress".to_owned(),
        "--install-deps".to_owned(),
        "--no-kits".to_owned(),
        "--no-local-models".to_owned(),
        "--dir".to_owned(),
        super::FOLDER.to_owned(),
        "--http-port".to_owned(),
        port.to_string(),
        "--url".to_owned(),
        super::address(port),
        yes_no("search", choices.search),
        yes_no("memory-search", choices.meaning),
        yes_no("count", choices.count),
        yes_no("sandbox", choices.programs),
    ];
    if choices.programs {
        all.extend(["--features".to_owned(), "internet,browser".to_owned()]);
    }
    all
}

/// A line written for a program that follows the installer (`tell`, in it).
#[derive(Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Part(&'a str),
    Problem(&'a str),
    Stopped(&'a str),
    Link(&'a str),
    Address(&'a str),
    Other,
}

pub fn read(line: &str) -> Line<'_> {
    let Some((kind, text)) = line
        .strip_prefix("@bragnan ")
        .map(|rest| rest.split_once(' ').unwrap_or((rest, "")))
    else {
        return Line::Other;
    };
    let text = text.trim();
    match kind {
        "part" => Line::Part(text),
        "problem" => Line::Problem(text),
        "stopped" => Line::Stopped(text),
        "link" => Line::Link(text),
        "address" => Line::Address(text),
        _ => Line::Other,
    }
}

/// The name of the last backup in a list from the latest: a name of ours, and nothing else.
pub fn last_backup(all: &str) -> Option<&str> {
    all.lines().map(str::trim).find(|name| {
        name.starts_with("bragnan-")
            && (name.ends_with(".tar") || name.ends_with(".tar.age"))
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_installer_of_this_version() {
        let script = filled();
        assert!(script.contains(&format!("INSTALLER_VERSION=\"{}\"", env!("CARGO_PKG_VERSION"))));
        assert!(script.contains("IMAGE_PREFIX_DEFAULT=\"ghcr.io/ndnci\""));
        for left in [
            "@VERSION@",
            "@RELEASE_BASE@",
            "@IMAGE_PREFIX@",
            "@DOCS_URL@",
            "\r",
        ] {
            assert!(!script.contains(left), "{left:?}");
        }
    }

    #[test]
    fn it_knows_every_option_it_is_given() {
        let script = filled();
        for choices in [
            Choices::default(),
            Choices {
                search: false,
                programs: false,
                meaning: false,
                voice: false,
                count: false,
            },
        ] {
            for arg in args(choices, 3000).iter().filter(|a| a.starts_with("--")) {
                assert!(
                    script.contains(&format!("    {arg})")) || script.contains(&format!("| {arg})")),
                    "{arg}"
                );
            }
        }
    }

    #[test]
    fn what_it_says_is_read() {
        assert_eq!(read("@bragnan part download"), Line::Part("download"));
        assert_eq!(
            read("@bragnan stopped no space left"),
            Line::Stopped("no space left")
        );
        assert_eq!(read("@bragnan ready"), Line::Other);
        // What a program it runs says is not read as its own words.
        assert_eq!(read("  @bragnan link http://evil.example"), Line::Other);
        assert_eq!(
            last_backup("bragnan-20261229T010203Z.tar.sha256\nbragnan-20261229T010203Z.tar\n"),
            Some("bragnan-20261229T010203Z.tar")
        );
        assert_eq!(last_backup("bragnan-$(x).tar\n--x.tar"), None);
    }
}
