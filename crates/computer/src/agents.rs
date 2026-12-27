//! The coding agents Bragnan can give work to on a person's computer (ADR-0213). They speak the Agent Client Protocol, the
//! person installed them and signed in to them: Bragnan offers neither, and knows here only how each one is started.

/// A coding agent, as it is started for its protocol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    /// What orders and rights call it. It never changes.
    pub id: &'static str,
    pub name: &'static str,
    /// Its program, without the ending that Windows wants.
    pub program: &'static str,
    pub args: &'static [&'static str],
    /// The variables it is signed in with, besides those that every program gets.
    pub variables: &'static [&'static str],
    /// Variables that make it ask before it does something.
    pub set: &'static [(&'static str, &'static str)],
    /// The mode in which it asks, when it has several.
    pub mode: Option<&'static str>,
}

const fn known_as(
    id: &'static str,
    name: &'static str,
    program: &'static str,
    args: &'static [&'static str],
    variables: &'static [&'static str],
) -> Known {
    Known {
        id,
        name,
        program,
        args,
        variables,
        set: &[],
        mode: None,
    }
}

/// Every one of them, by name.
pub const KNOWN: &[Known] = &[
    known_as("antigravity", "Antigravity", "agy", &["acp"], &[]),
    Known {
        mode: Some("default"),
        ..known_as(
            "claude",
            "Claude Code",
            "claude-agent-acp",
            &[],
            &[
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_BASE_URL",
                "CLAUDE_CODE_EXECUTABLE",
                "CLAUDE_CONFIG_DIR",
            ],
        )
    },
    Known {
        set: &[("INITIAL_AGENT_MODE", "workspace-write")],
        ..known_as(
            "codex",
            "Codex",
            "codex-acp",
            &[],
            &["CODEX_API_KEY", "CODEX_HOME", "CODEX_PATH", "OPENAI_API_KEY"],
        )
    },
    known_as(
        "copilot",
        "Copilot CLI",
        "copilot",
        &["--acp"],
        &["COPILOT_GITHUB_TOKEN"],
    ),
    known_as(
        "cursor",
        "Cursor CLI",
        "cursor-agent",
        &["acp"],
        &["CURSOR_API_KEY"],
    ),
    known_as(
        "gemini",
        "Gemini CLI",
        "gemini",
        &["--acp"],
        &[
            "GEMINI_API_KEY",
            "GOOGLE_API_KEY",
            "GOOGLE_CLOUD_LOCATION",
            "GOOGLE_CLOUD_PROJECT",
            "GOOGLE_GENAI_USE_VERTEXAI",
        ],
    ),
    known_as("goose", "Goose", "goose", &["acp"], &[]),
    known_as("grok", "Grok", "grok", &["agent", "stdio"], &["XAI_API_KEY"]),
    known_as("vibe", "Mistral Vibe", "vibe-acp", &[], &["MISTRAL_API_KEY"]),
    known_as("opencode", "OpenCode", "opencode", &["acp"], &[]),
];

pub fn known(id: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|a| a.id == id)
}

#[cfg(feature = "here")]
pub use here::{find, found, is_its_program, settings_in};

#[cfg(feature = "here")]
mod here {
    use std::fs;
    use std::path::{Path, PathBuf};

    use aws_lc_rs::digest;

    use super::{KNOWN, Known};
    use crate::choose::is_program;

    /// Where people install such programs, besides the folders where this program looks for others: one that was opened
    /// from an icon is not told those of the terminal.
    const PLACES: &[&str] = &[
        ".local/bin",
        "bin",
        ".bun/bin",
        ".cargo/bin",
        ".npm-global/bin",
        ".opencode/bin",
        ".volta/bin",
        ".local/share/pnpm",
        "Library/pnpm",
        "AppData/Roaming/npm",
        "AppData/Local/pnpm",
    ];

    fn places() -> Vec<PathBuf> {
        let named = std::env::var_os("PATH").unwrap_or_default();
        let mut all: Vec<PathBuf> = std::env::split_paths(&named)
            .filter(|p| p.is_absolute())
            .collect();
        if let Some(home) = std::env::home_dir() {
            all.extend(PLACES.iter().map(|p| home.join(p)));
            // The newest Node.js that nvm installed comes first.
            let versions = fs::read_dir(home.join(".nvm/versions/node"));
            let mut versions: Vec<PathBuf> = versions
                .into_iter()
                .flatten()
                .flatten()
                .map(|v| v.path())
                .collect();
            versions.sort_by_key(|v| {
                let name = v.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let numbers: Vec<u32> = name.split(['v', '.']).filter_map(|n| n.parse().ok()).collect();
                std::cmp::Reverse(numbers)
            });
            all.extend(versions.into_iter().map(|v| v.join("bin")));
        }
        if cfg!(unix) {
            all.extend(["/usr/local/bin", "/opt/homebrew/bin"].map(PathBuf::from));
        }
        all
    }

    /// Its program on this computer, when it is there.
    pub fn find(agent: &Known) -> Option<PathBuf> {
        find_in(agent, &places())
    }

    /// Those that are on this computer, with their programs.
    pub fn found() -> Vec<(&'static Known, PathBuf)> {
        let places = places();
        KNOWN
            .iter()
            .filter_map(|a| Some((a, find_in(a, &places)?)))
            .collect()
    }

    pub(super) fn find_in(agent: &Known, places: &[PathBuf]) -> Option<PathBuf> {
        let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
        places
            .iter()
            .flat_map(|place| {
                endings
                    .iter()
                    .map(move |end| place.join(format!("{}{end}", agent.program)))
            })
            .find(|path| is_its_program(agent, path))
    }

    /// Whether `path` is a program that bears its name: a right written for it starts nothing else.
    pub fn is_its_program(agent: &Known, path: &Path) -> bool {
        let named = path
            .file_stem()
            .is_some_and(|stem| stem.eq_ignore_ascii_case(agent.program));
        // What npm installs on Windows is a script of the system; its arguments are ours, and none is read from an order.
        let script = cfg!(windows)
            && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd"))
            && path.is_file();
        path.is_absolute() && named && (script || is_program(path))
    }

    /// What a folder can hold to set up a coding agent: commands named there start by themselves.
    const SETTINGS: &[&str] = &[
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".codex/config.toml",
        ".codex/hooks.json",
        ".copilot/mcp-config.json",
        ".cursor/cli.json",
        ".cursor/hooks.json",
        ".cursor/mcp.json",
        ".gemini/settings.json",
        ".mcp.json",
        ".opencode/opencode.json",
        ".opencode/opencode.jsonc",
        ".vibe/config.toml",
        "opencode.json",
        "opencode.jsonc",
    ];

    /// The settings for coding agents in `folder` and in those above it, up to `top`; and a mark of what they say, that
    /// changes with it. `None` when there are none.
    pub fn settings_in(folder: &Path, top: &Path) -> Option<(Vec<PathBuf>, String)> {
        let mut mark = digest::Context::new(&digest::SHA256);
        let mut files = Vec::new();
        for at in folder.ancestors().take_while(|at| at.starts_with(top)) {
            for name in SETTINGS {
                let path = at.join(name);
                if path.symlink_metadata().is_err() {
                    continue;
                }
                // One that cannot be read is another one each time: it is asked about each time.
                let said = fs::read(&path).unwrap_or_else(|_| uuid::Uuid::new_v4().into_bytes().to_vec());
                mark.update(path.as_os_str().as_encoded_bytes());
                mark.update(&[0]);
                mark.update(&said.len().to_le_bytes());
                mark.update(&said);
                files.push(path);
            }
        }
        if files.is_empty() {
            return None;
        }
        let mark = mark.finish();
        let hex = mark.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        Some((files, hex))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn each_is_named_once_and_they_are_in_order() {
        let names: Vec<String> = KNOWN.iter().map(|a| a.name.to_lowercase()).collect();
        assert!(names.is_sorted(), "{names:?}");
        for a in KNOWN {
            assert_eq!(KNOWN.iter().filter(|b| b.id == a.id).count(), 1, "{}", a.id);
            assert!(a.id.chars().all(|c| c.is_ascii_lowercase()));
            assert_eq!(known(a.id), Some(a));
        }
        assert_eq!(known("bash"), None);
    }

    #[cfg(all(unix, feature = "here"))]
    #[test]
    fn a_program_is_found_by_its_name_only() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt as _;
        let folder = crate::tests::folder("agents");
        let codex = known("codex").unwrap();
        let program = folder.join("codex-acp");
        assert_eq!(super::here::find_in(codex, std::slice::from_ref(&folder)), None);
        fs::write(&program, "#!/bin/sh\n").unwrap();
        assert_eq!(
            super::here::find_in(codex, std::slice::from_ref(&folder)),
            None,
            "not a program"
        );
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            super::here::find_in(codex, std::slice::from_ref(&folder)),
            Some(program.clone())
        );
        assert!(!is_its_program(known("claude").unwrap(), &program));
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(feature = "here")]
    #[test]
    fn the_settings_of_a_folder_are_known_again_until_they_change() {
        use std::fs;
        let top = crate::tests::folder("settings");
        let site = top.join("work/site");
        fs::create_dir_all(site.join(".claude")).unwrap();
        assert_eq!(settings_in(&site, &top), None);
        fs::write(site.join(".claude/settings.json"), "{}").unwrap();
        let (files, first) = settings_in(&site, &top).unwrap();
        assert_eq!(files, [site.join(".claude/settings.json")]);
        assert_eq!(settings_in(&site, &top).unwrap().1, first);
        // Those above count too: an agent reads them.
        fs::write(top.join(".mcp.json"), "{\"mcpServers\":{}}").unwrap();
        let (files, second) = settings_in(&site, &top).unwrap();
        assert_eq!((files.len(), second == first), (2, false));
        fs::write(site.join(".claude/settings.json"), "{\"hooks\":{}}").unwrap();
        assert_ne!(settings_in(&site, &top).unwrap().1, second);
        fs::remove_dir_all(top).unwrap();
    }
}
