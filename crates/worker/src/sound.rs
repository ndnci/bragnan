//! The sound of recordings and videos, read by ffmpeg in a process of its own (ADR-0167).
//!
//! A recording comes from anyone, and what decodes sound is a large program in C: it runs like the reader of documents
//! ([`crate::memory_jobs`]), with no environment, no right to write files, and limited time and memory. The one of the
//! server's image is built with the decoders of sound alone: no network, no playlist, no picture.

use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use bragnan_agent::recordings::{self, Ears, Measured, Sound, Unheard};
use bragnan_providers::BoxFuture;
use tokio::io::AsyncReadExt;

/// The one of the server's image; elsewhere, the computer's own.
const OURS: &str = "/usr/local/lib/bragnan/ffmpeg";
/// Processor time of one reading: hours of sound are decoded in a minute or two.
const CPU_SECONDS: u64 = 600;
const MEMORY_BYTES: u64 = 1024 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(900);
/// What is read of its messages: the silences of hours of sound.
const MAX_SAID_BYTES: u64 = 4 * 1024 * 1024;
/// Two minutes at 16 kHz take under 4 MB, uncompressed.
const MAX_CUT_BYTES: u64 = 8 * 1024 * 1024;
/// Quieter than this for that long is a silence.
const SILENCES: &str = "aresample=16000,silencedetect=n=-35dB:d=0.4";

/// `bragnan-worker sound <arguments of ffmpeg>`: becomes ffmpeg, once the limits of this process are set.
pub fn sound_main(args: &[String]) -> ExitCode {
    let limits = [
        (rlimit::Resource::CPU, CPU_SECONDS),
        (rlimit::Resource::AS, MEMORY_BYTES),
        (rlimit::Resource::FSIZE, 0),
        (rlimit::Resource::NOFILE, 32),
        (rlimit::Resource::CORE, 0),
    ];
    for (r, v) in limits {
        if r.set(v, v).is_err() {
            eprintln!("could not apply resource limits");
            return ExitCode::from(3);
        }
    }
    let program = if Path::new(OURS).exists() {
        OURS
    } else {
        "/usr/bin/ffmpeg"
    };
    let failed = std::process::Command::new(program).args(args).env_clear().exec();
    eprintln!("ffmpeg could not start: {failed}");
    ExitCode::from(4)
}

/// Reads sounds with ffmpeg.
pub struct Ffmpeg;

/// What writes down recordings, where the instance allows it.
pub fn ears(cfg: &bragnan_core::config::Config) -> Option<Ears> {
    let local = bragnan_agent::voice_local::LocalVoice::from_config(cfg);
    cfg.features
        .has(recordings::FEATURE)
        .then(|| Ears::new(std::sync::Arc::new(Ffmpeg), local, cfg.mode))
}

/// What joins calls (ADR-0222), where the instance allows it: a browser, and ears that no recording needs to be allowed for.
pub fn of_calls(cfg: &bragnan_core::config::Config) -> Option<bragnan_agent::tools::meetings::Access> {
    let client = bragnan_sandbox::client::SandboxClient::from_config(cfg)?;
    let local = bragnan_agent::voice_local::LocalVoice::from_config(cfg);
    cfg.features
        .has(bragnan_agent::meetings::FEATURE)
        .then(|| bragnan_agent::tools::meetings::Access {
            client,
            ears: Ears::new(std::sync::Arc::new(Ffmpeg), local, cfg.mode),
        })
}

struct Said {
    out: Vec<u8>,
    messages: String,
}

/// Runs ffmpeg on `file`, which it gets open: it is told no path, and opens nothing else.
async fn run<S: AsRef<OsStr>>(file: &Path, before: &[S], after: &[&str], most: u64) -> Result<Said, Unheard> {
    let broken = |m: &str| Unheard::Unreadable(m.to_owned());
    let input = std::fs::File::open(file).map_err(|_| broken("the file could not be opened"))?;
    let exe = std::env::current_exe().map_err(|_| broken("its reader is unavailable"))?;
    let mut child = tokio::process::Command::new(exe)
        .arg("sound")
        .args(["-nostdin", "-hide_banner", "-nostats", "-threads", "1"])
        .args(["-protocol_whitelist", "file"])
        .args(before)
        .args(["-i", "/dev/stdin", "-map", "0:a:0"])
        .args(after)
        .env_clear()
        .stdin(Stdio::from(input))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| broken("its reader could not start"))?;
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(broken("its reader could not start"));
    };
    let answer = async {
        let (mut out, mut messages) = (Vec::new(), Vec::new());
        let (mut stdout, mut stderr) = (stdout.take(most), stderr.take(MAX_SAID_BYTES));
        let (a, b) = tokio::join!(stdout.read_to_end(&mut out), stderr.read_to_end(&mut messages));
        (a.and(b), child.wait().await, out, messages)
    };
    let (read, status, out, messages) = tokio::time::timeout(TIMEOUT, answer)
        .await
        .map_err(|_| broken("reading it took too long"))?;
    let messages = String::from_utf8_lossy(&messages).into_owned();
    match (read, status) {
        (Ok(_), Ok(status)) if status.success() => Ok(Said { out, messages }),
        (_, Ok(status)) if status.code() == Some(4) => {
            Err(broken("this server has no ffmpeg to read sounds"))
        }
        _ => {
            tracing::debug!(said = %messages.chars().take(400).collect::<String>(), "a sound could not be read");
            Err(broken(
                "there is no sound in the file, or its format is not known",
            ))
        }
    }
}

/// The silences ffmpeg found, and how long the sound lasts.
fn measured(said: &Said) -> Option<Measured> {
    let after = |line: &str, key: &str| -> Option<f64> {
        let rest = &line[line.find(key)? + key.len()..];
        rest.split_whitespace().next()?.parse().ok()
    };
    let progress = String::from_utf8_lossy(&said.out);
    let seconds = progress
        .lines()
        .filter_map(|l| l.strip_prefix("out_time_us=")?.trim().parse::<f64>().ok())
        .next_back()?
        / 1e6;
    let mut silences = Vec::new();
    let mut since = None;
    for line in said.messages.lines().filter(|l| l.contains("silencedetect")) {
        if let Some(from) = after(line, "silence_start:") {
            since = Some(from.max(0.0));
        } else if let (Some(from), Some(to)) = (since, after(line, "silence_end:")) {
            silences.push((from, to));
            since = None;
        }
    }
    // Quiet until the end.
    silences.extend(since.map(|from| (from, seconds.max(from))));
    Some(Measured { seconds, silences })
}

impl Sound for Ffmpeg {
    fn measure<'a>(&'a self, file: &'a Path) -> BoxFuture<'a, Result<Measured, Unheard>> {
        Box::pin(async move {
            let after = ["-af", SILENCES, "-f", "null", "-progress", "pipe:1", "-"];
            let said = run::<&str>(file, &[], &after, MAX_SAID_BYTES).await?;
            measured(&said).ok_or_else(|| Unheard::Unreadable("its length is not known".into()))
        })
    }

    fn cut<'a>(&'a self, file: &'a Path, from: f64, to: f64) -> BoxFuture<'a, Result<Vec<u8>, Unheard>> {
        Box::pin(async move {
            let before = [
                "-ss".to_owned(),
                format!("{from:.3}"),
                "-t".to_owned(),
                format!("{:.3}", to - from),
            ];
            let after = ["-ac", "1", "-ar", "16000", "-c:a", "flac", "-f", "flac", "pipe:1"];
            let said = run(file, &before, &after, MAX_CUT_BYTES).await?;
            if said.out.is_empty() {
                return Err(Unheard::Unreadable("a part of it has no sound".into()));
            }
            Ok(said.out)
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_length_and_the_silences_are_read_from_what_ffmpeg_says() {
        let said = Said {
            out: b"out_time_us=40000000\nprogress=continue\nout_time_us=83007000\nprogress=end\n".to_vec(),
            messages: "Input #0\n[silencedetect @ 0x7176] silence_start: -0.01\n\
                       [silencedetect @ 0x7176] silence_end: 2.5 | silence_duration: 2.51\n\
                       [silencedetect @ 0x7176] silence_start: 80.25\n"
                .into(),
        };
        let m = measured(&said).unwrap();
        assert_eq!(m.seconds, 83.007);
        assert_eq!(m.silences, [(0.0, 2.5), (80.25, 83.007)]);
        let nothing = Said {
            out: Vec::new(),
            messages: String::new(),
        };
        assert_eq!(measured(&nothing), None);
    }
}
