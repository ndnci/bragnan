//! Structured logging initialisation. Logs and metrics never leave the instance by themselves.

use std::path::Path;

use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::{EnvFilter, Layer, fmt, prelude::*};

use crate::config::{Config, LogFormat};

/// Installs the global tracing subscriber. Safe to call once per process.
///
/// Logs always go to standard output. With `BRAGNAN_LOG_DIR`, they are also written to
/// `<dir>/<process>.YYYY-MM-DD.log`, a new file each day, keeping `BRAGNAN_LOG_KEEP_DAYS` files.
/// Keep the returned guard alive until the process exits, or the last lines are lost.
pub fn init_for(cfg: &Config, process: &str) -> Option<WorkerGuard> {
    let (file, guard) = match cfg
        .log_dir
        .as_deref()
        .map(|d| file_writer(d, process, cfg.log_keep_days))
    {
        Some(Ok((writer, guard))) => (Some(writer), Some(guard)),
        Some(Err(e)) => {
            eprintln!("cannot write logs to BRAGNAN_LOG_DIR ({e}); logging to standard output only");
            (None, None)
        }
        None => (None, None),
    };
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let stdout = layer(cfg.log_format, std::io::stdout, true);
    let file = file.map(|w| layer(cfg.log_format, w, false));
    if tracing_subscriber::registry()
        .with(filter)
        .with(stdout)
        .with(file)
        .try_init()
        .is_err()
    {
        tracing::debug!("tracing subscriber already installed");
    }
    guard
}

fn layer<S, W>(format: LogFormat, writer: W, ansi: bool) -> Box<dyn Layer<S> + Send + Sync>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
    W: for<'w> fmt::MakeWriter<'w> + Send + Sync + 'static,
{
    match format {
        LogFormat::Json => fmt::layer()
            .json()
            .with_current_span(true)
            .with_target(true)
            .with_writer(writer)
            .boxed(),
        LogFormat::Pretty => fmt::layer()
            .with_target(false)
            .with_ansi(ansi)
            .with_writer(writer)
            .boxed(),
    }
}

fn file_writer(
    dir: &Path,
    process: &str,
    keep: usize,
) -> Result<(tracing_appender::non_blocking::NonBlocking, WorkerGuard), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(process)
        .filename_suffix("log")
        .max_log_files(keep)
        .build(dir)
        .map_err(|e| e.to_string())?;
    Ok(tracing_appender::non_blocking(appender))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn writes_a_dated_file_in_the_log_directory() {
        let dir = std::env::temp_dir().join(format!("bragnan-logs-{}", std::process::id()));
        let (writer, guard) = file_writer(&dir, "bragnan-test", 3).unwrap();
        let subscriber = tracing_subscriber::registry().with(layer(LogFormat::Json, writer, false));
        tracing::subscriber::with_default(subscriber, || tracing::info!(answer = 42, "hello"));
        drop(guard);
        let files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1);
        let name = files[0].file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("bragnan-test.") && name.ends_with(".log"),
            "{name}"
        );
        let text = std::fs::read_to_string(&files[0]).unwrap();
        assert!(text.contains("\"answer\":42"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
