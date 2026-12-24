//! A later version of this app (ADR-0143): taken from the releases of the project when the person asks for it,
//! and installed only when the project signed it, for that very version.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::AppHandle;
use tauri::utils::config::BundleType;
use tauri::utils::platform::bundle_type;
use tauri_plugin_updater::{Error, Update, UpdaterExt as _};

use crate::home::Trouble;
use crate::work;

/// The releases answer, or the person is told.
const ANSWERS: Duration = Duration::from_secs(30);
/// Between two pieces of the file: a slow connection is not cut, a dead one is.
const SILENT: Duration = Duration::from_secs(60);

static UPDATING: AtomicBool = AtomicBool::new(false);

/// Downloads the latest version, checks it, puts it in the place of this one, and starts it.
#[tauri::command]
pub async fn update_now(app: AppHandle) -> Result<(), Trouble> {
    // What is being done on this computer would end in the middle.
    if work::state(&app).is_some_and(|s| s.now.is_some()) {
        return Err("update_working");
    }
    if UPDATING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let done = install(&app).await;
    UPDATING.store(false, Ordering::SeqCst);
    done?;
    app.request_restart();
    Ok(())
}

async fn install(app: &AppHandle) -> Result<(), Trouble> {
    let updater = app
        .updater_builder()
        .configure_client(|c| c.connect_timeout(ANSWERS).read_timeout(SILENT))
        .build()
        .map_err(|e| code_of(&e))?;
    let Some(update) = updater.check().await.map_err(|e| code_of(&e))? else {
        // The instance has it already, and the releases do not yet: it is being published.
        return Err("update_not_yet");
    };
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| code_of(&e))?;
    // It waits for the person's password, or writes a large file.
    tauri::async_runtime::spawn_blocking(move || put(&update, &bytes))
        .await
        .map_err(|_| "update")?
}

fn code_of(e: &Error) -> Trouble {
    match e {
        Error::Reqwest(_) | Error::Network(_) | Error::ReleaseNotFound => "update_unreachable",
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => "update_not_ours",
        _ => "update",
    }
}

fn put(update: &Update, bytes: &[u8]) -> Result<(), Trouble> {
    match bundle_type() {
        Some(BundleType::Deb) => package(update, bytes, ["dpkg", "-i"], ".deb"),
        Some(BundleType::Rpm) => package(update, bytes, ["rpm", "-U"], ".rpm"),
        _ => update.install(bytes).map_err(|e| code_of(&e)),
    }
}

/// A package of the system is installed by the system, which asks for the password itself. The updater would ask
/// for it in a window of its own when that does not work: this app never sees a password.
#[cfg(target_os = "linux")]
fn package(update: &Update, bytes: &[u8], install: [&str; 2], ends: &str) -> Result<(), Trouble> {
    use std::io::Write as _;

    update.verify(bytes).map_err(|e| code_of(&e))?;
    let mut file = tempfile::Builder::new()
        .prefix("bragnan-")
        .suffix(ends)
        .tempfile()
        .map_err(|_| "update")?;
    file.write_all(bytes).map_err(|_| "update")?;
    let done = std::process::Command::new("pkexec")
        .args(install)
        .arg(file.path())
        .status();
    match done {
        Ok(status) if status.success() => Ok(()),
        // The person closed the question.
        Ok(status) if status.code() == Some(126) => Err("update_declined"),
        _ => Err("update"),
    }
}

#[cfg(not(target_os = "linux"))]
fn package(_: &Update, _: &[u8], _: [&str; 2], _: &str) -> Result<(), Trouble> {
    Err("update")
}
