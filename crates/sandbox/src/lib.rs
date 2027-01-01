//! Code sandbox (X-003, ADR-0025).
//!
//! Untrusted code (written by the model, or by a person through the model) never runs in the core
//! or the agent. It runs in a fresh container per run, started by a **separate controller**
//! (`bragnan-sandbox`, the only process with access to the container engine) that the worker calls
//! over HTTP with a shared token.
//!
//! Each run gets: gVisor (`runsc`) when the engine has it, a non-root user, a read-only root file
//! system, no capabilities, `no-new-privileges`, the engine's default seccomp profile, limits on
//! memory, CPU, processes and open files, size-limited `tmpfs` for `/work` and `/tmp`, and no
//! network. A run may ask for network when the controller allows some (ADR-0026): it then gets an
//! internal network of its own whose only way out is an egress proxy for that run, which applies
//! the controller's rules and records every destination. The code and its input files go in as a tar archive on standard input; the results
//! (output streams, exit status, files written to `out/`) come back as a tar archive on standard
//! output. The container is removed after the run, whatever happened.
//!
//! - [`docker`]: a minimal Docker Engine API client over the Unix socket (controller only).
//! - [`runner`]: one run, from request to result (controller only).
//! - [`gate`]: whether the engine starts containers, and what stops the sandbox when it does not.
//! - [`images`]: the images pulled when their feature is turned on, and removed when it is off.
//! - [`fit`]: the limits that follow the server the sandbox runs on.
//! - [`limits`]: who decides each limit, and what applies.
//! - [`machine`]: a controller that serves an instance from another machine.
//! - [`session`]: programs that stay up and answer JSON-RPC on their standard streams (MCP
//!   servers over stdio), in the same containers.
//! - [`workshop`]: a home that stays, for the software a person's assistant installs.
//! - [`server`]: the controller's HTTP API.
//! - [`client`]: what the worker uses to ask for a run.
//! - [`asking`]: programs that use Bragnan while they run.

pub mod archive;
pub mod asking;
pub mod client;
pub mod docker;
pub mod fit;
pub mod gate;
pub mod images;
pub mod kits;
pub mod limits;
pub mod machine;
pub mod pull;
pub mod runner;
pub mod server;
pub mod session;
#[cfg(feature = "testing")]
pub mod testing;
pub mod waiting;
pub mod workshop;

use serde::{Deserialize, Serialize};

/// Largest program, in bytes.
pub const MAX_CODE: usize = 200 * 1024;
/// Input files of one run: how many, and their total size.
pub const MAX_INPUT_FILES: usize = 20;
pub const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
/// Output streams are cut at this size (each).
pub const MAX_STREAM: usize = 64 * 1024;
/// Output files: how many are returned, the largest returned with its content, and the total.
pub const MAX_OUTPUT_FILES: usize = 20;
pub const MAX_OUTPUT_FILE: usize = 2 * 1024 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
/// Run time, in seconds.
pub const DEFAULT_TIMEOUT: u32 = 30;
pub const MAX_TIMEOUT: u32 = 300;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Python,
    Node,
    Bash,
    /// An app to compile to WebAssembly and test (ADR-0032), in the build image: the program is
    /// its `src/lib.rs`, other modules are input files named `src/<name>.rs`.
    App,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Language::Python => "python",
            Language::Node => "node",
            Language::Bash => "bash",
            Language::App => "app",
        }
    }

    /// The file the program is written to.
    pub fn main_file(self) -> &'static str {
        match self {
            Language::Python => "main.py",
            Language::Node => "main.js",
            Language::Bash => "main.sh",
            Language::App => "lib.rs",
        }
    }
}

/// A file given to the program, at `in/<name>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InputFile {
    /// A relative path: letters, digits, `.`, `-`, `_` and `/`, no `..`, at most 100 bytes.
    pub name: String,
    /// The content, base64.
    pub content_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRequest {
    pub language: Language,
    pub code: String,
    #[serde(default)]
    pub files: Vec<InputFile>,
    /// Seconds; [`DEFAULT_TIMEOUT`] when absent, at most [`MAX_TIMEOUT`].
    #[serde(default)]
    pub timeout_secs: Option<u32>,
    /// Reach the network through the egress proxy (refused when the controller allows none).
    #[serde(default)]
    pub network: bool,
    /// With `network`, the sites the instance allows (ADR-0045): the run reaches only those the
    /// controller allows as well. Absent: everything the controller allows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<Vec<String>>,
    /// With `network`, the way out everything goes by (ADR-0137). Nothing goes directly in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<bragnan_net::way_out::Written>,
}

/// A destination a run asked the egress proxy for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkUse {
    pub host: String,
    pub port: u16,
    /// Why it was refused (`not_allowed`, `port`, `address`, `unresolvable`, `unreachable`,
    /// `limit`, `bad_request`); absent when the connection was made.
    pub refused: Option<String>,
    pub sent: u64,
    pub received: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The program ended by itself (see the exit code).
    Exited,
    /// Stopped at the time limit.
    TimedOut,
    /// Killed, most often for using too much memory.
    Killed,
}

/// A file the program wrote under `out/`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputFile {
    pub name: String,
    pub size: u64,
    /// Absent when the file is larger than [`MAX_OUTPUT_FILE`] or past [`MAX_OUTPUT_BYTES`].
    pub content_base64: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub outcome: Outcome,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    pub files: Vec<OutputFile>,
    pub duration_ms: u64,
    /// `gvisor` (runsc) or `container` (the engine's default runtime).
    pub isolation: String,
    /// Destinations asked of the egress proxy, in order (runs with network only).
    #[serde(default)]
    pub network: Vec<NetworkUse>,
}

/// Why a run could not be made. The message is safe to show.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("{0}")]
    Invalid(String),
    #[error("The sandbox is busy. Try again in a moment.")]
    Busy,
    #[error("The sandbox could not run the program.")]
    Failed,
    /// The container was refused: nothing ran, and trying again changes nothing.
    #[error(
        "The sandbox could not start: nothing ran. It is the server that has a problem, not the program or the \
         site: do not try again, and tell the user that an administrator finds why in Administration, Health."
    )]
    NotStarted,
}

/// A relative path inside the work directory: no `..`, no absolute path, a short safe alphabet.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('/')
        && !name.ends_with('/')
        && name.split('/').count() <= 4
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".." && !part.starts_with('.'))
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_work_directory() {
        for ok in ["data.csv", "a/b.txt", "report-2026_v1.md", "x/y/z/w"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in [
            "",
            "/etc/passwd",
            "../x",
            "a/../b",
            "a//b",
            "a/",
            ".env",
            "a/.hidden",
            "sp ace",
            "é",
            "a/b/c/d/e",
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(!valid_name(&"a".repeat(101)));
    }
}
