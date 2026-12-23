//! Science kits (ADR-0100): software environments for the workshop (ADR-0090), installed once for
//! the whole instance by an administrator and read-only in everyone's workshop.
//!
//! The catalog (`kits/kits.json`) is part of the binary: each kit is a list of conda-forge (and
//! Bioconda) packages at fixed versions. `instance_kits` records what an administrator asked for;
//! the worker's [`follow`] asks the sandbox controller to install, update or delete, one at a time,
//! and deletes the folders nobody uses any more. A kit whose update failed keeps its version.

use std::sync::LazyLock;
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, db_err, sqlx, tries};
use bragnan_sandbox::client::SandboxClient;
use bragnan_sandbox::kits::{KitsState, Recipe};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// While something is asked of the controller.
const FOLLOW_EVERY: Duration = Duration::from_secs(20);
/// Otherwise, to delete what is no longer used.
const REST: Duration = Duration::from_secs(10 * 60);
/// How long workshops keep the folder an update replaced: a workshop lives an hour at most.
const KEEP_REPLACED: time::Duration = time::Duration::minutes(70);

/// A kit of the catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = KitRecipe)]
pub struct Kit {
    pub id: String,
    pub version: String,
    pub channels: Vec<String>,
    /// conda-forge packages at fixed versions (`pandas=3.1.2`).
    pub packages: Vec<String>,
    /// The processors it exists for: `x86_64`, `aarch64`.
    pub platforms: Vec<String>,
    /// What an installation downloads, and about what it takes on the disk, in megabytes.
    pub download_mb: u64,
    pub disk_mb: u64,
    /// The memory a workshop should have to use it well.
    pub memory_mb: u64,
    /// Its main commands, for the assistant.
    pub commands: String,
    /// What it holds, for the assistant (people read the translated text of the app).
    pub about: String,
    /// The licenses of its main packages (SPDX).
    pub licenses: Vec<String>,
    /// The skills that come with it (`skills/<name>`).
    pub skills: Vec<String>,
    /// It is about health: not a medical device.
    pub medical: bool,
}

impl Kit {
    pub fn folder(&self) -> String {
        format!("{}-{}", self.id, self.version)
    }

    pub fn recipe(&self) -> Recipe {
        Recipe {
            id: self.id.clone(),
            version: self.version.clone(),
            channels: self.channels.clone(),
            packages: self.packages.clone(),
        }
    }

    /// It exists for the processor of this server.
    pub fn runs_here(&self) -> bool {
        self.platforms.iter().any(|p| p == std::env::consts::ARCH)
    }
}

#[derive(Deserialize)]
struct Catalog {
    kits: Vec<Kit>,
}

static CATALOG: LazyLock<Vec<Kit>> = LazyLock::new(|| {
    serde_json::from_str::<Catalog>(include_str!("../../../kits/kits.json"))
        .map(|c| c.kits)
        .unwrap_or_else(|e| {
            // A test reads it: this cannot happen in a build that passed.
            tracing::error!(error = %e, "the catalog of kits could not be read");
            Vec::new()
        })
});

/// Every kit of this version of Bragnan.
pub fn catalog() -> &'static [Kit] {
    &CATALOG
}

pub fn find(id: &str) -> Option<&'static Kit> {
    CATALOG.iter().find(|k| k.id == id)
}

/// How well a kit would fit on this server: green, orange or red on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = KitFit)]
pub enum Fit {
    Good,
    Tight,
    No,
}

/// Why a kit does not fit well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = KitFitReason)]
pub enum FitReason {
    /// It does not exist for this server's processor.
    Processor,
    /// The disk has not enough free space for it.
    Disk,
    /// It would leave little free space.
    DiskTight,
    /// A workshop has less memory than it should.
    Memory,
}

/// What the server offers a kit: the free disk and the memory of a workshop, when known.
#[derive(Debug, Clone, Copy, Default)]
pub struct Room {
    pub free_bytes: Option<u64>,
    pub workshop_memory_mb: Option<u64>,
    /// The free space under which workshops stop.
    pub keep_free_bytes: u64,
}

/// How well a kit fits, and why.
pub fn fit(kit: &Kit, room: Room, installed: bool) -> (Fit, Vec<FitReason>) {
    let mut reasons = Vec::new();
    let mut worst = Fit::Good;
    if !kit.runs_here() {
        return (Fit::No, vec![FitReason::Processor]);
    }
    if !installed && let Some(free) = room.free_bytes {
        let need = (kit.disk_mb << 20) + room.keep_free_bytes;
        if free < need + bragnan_sandbox::kits::ROOM {
            reasons.push(FitReason::Disk);
            worst = Fit::No;
        } else if free < need * 2 {
            reasons.push(FitReason::DiskTight);
            worst = Fit::Tight;
        }
    }
    if room.workshop_memory_mb.is_some_and(|m| m < kit.memory_mb) {
        reasons.push(FitReason::Memory);
        if worst == Fit::Good {
            worst = Fit::Tight;
        }
    }
    (worst, reasons)
}

/// A kit as `instance_kits` records it.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Row {
    pub kit: String,
    pub version: String,
    pub folder: Option<String>,
    pub state: String,
    pub error: Option<String>,
    pub bytes: Option<i64>,
    pub previous: Option<String>,
    pub replaced_at: Option<OffsetDateTime>,
    pub updated_at: OffsetDateTime,
}

pub async fn rows(db: &Db) -> Result<Vec<Row>, Error> {
    sqlx::query_as(
        "SELECT kit, version, folder, state, error, bytes, previous, replaced_at, updated_at
         FROM instance_kits ORDER BY kit",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)
}

/// The folders workshops are opened with.
pub async fn folders(db: &Db) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT folder FROM instance_kits WHERE folder IS NOT NULL AND state <> 'removing' ORDER BY kit",
    )
    .fetch_all(db.system())
    .await
    .map_err(db_err)
}

/// The kits workshops have, with their folder: for the assistant and the skills.
pub async fn installed(db: &Db) -> Result<Vec<(&'static Kit, String)>, Error> {
    Ok(folders(db)
        .await?
        .into_iter()
        .filter_map(|folder| {
            let (id, _) = folder.split_once('-')?;
            Some((find(id)?, folder))
        })
        .collect())
}

/// Installs a kit, or updates it to the catalog's version. Refused for a kit that does not exist
/// for this server's processor.
pub async fn want(db: &Db, id: &str, asked_by: Uuid) -> Result<(), Error> {
    let kit = find(id).ok_or_else(Error::not_found)?;
    if !kit.runs_here() {
        return Err(Error::new(
            ErrorKind::Validation,
            "This kit does not exist for the processor of this server.",
        ));
    }
    sqlx::query(
        "INSERT INTO instance_kits (kit, version, asked_by) VALUES ($1, $2, $3)
         ON CONFLICT (kit) DO UPDATE SET version = excluded.version, asked_by = excluded.asked_by,
             state = 'waiting', error = NULL, updated_at = now()
         WHERE instance_kits.state IN ('ready', 'failed', 'removing')",
    )
    .bind(&kit.id)
    .bind(&kit.version)
    .bind(asked_by)
    .execute(db.system())
    .await
    .map_err(db_err)?;
    Ok(())
}

/// Uninstalls a kit: workshops no longer get it, and its folder is deleted. False when it was not
/// installed.
pub async fn remove(db: &Db, id: &str, asked_by: Uuid) -> Result<bool, Error> {
    let n = sqlx::query(
        "UPDATE instance_kits SET state = 'removing', error = NULL, asked_by = $2, updated_at = now()
         WHERE kit = $1",
    )
    .bind(id)
    .bind(asked_by)
    .execute(db.system())
    .await
    .map_err(db_err)?
    .rows_affected();
    Ok(n > 0)
}

/// What to do next, given the rows and what the controller has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Start installing a kit's version.
    Install(String),
    /// Record that a kit's version is installed, in this folder of this size.
    Installed { kit: String, folder: String, bytes: u64 },
    /// Record that an installation failed.
    Failed { kit: String, error: String },
    /// Delete a folder of the volume.
    Delete(String),
    /// Forget an uninstalled kit.
    Forget(String),
}

/// The steps that bring the controller in line with the rows, in order. At most one installation
/// starts at a time.
pub fn plan(rows: &[Row], state: &KitsState, now: OffsetDateTime) -> Vec<Step> {
    let mut steps = Vec::new();
    let ready = |folder: &str| state.folders.iter().find(|f| f.folder == folder && f.ready);
    let mut starting = state.installing.is_some();
    for row in rows {
        let target = format!("{}-{}", row.kit, row.version);
        match row.state.as_str() {
            "removing" => {
                for f in [&row.folder, &row.previous].into_iter().flatten() {
                    if state.folders.iter().any(|x| &x.folder == f) {
                        steps.push(Step::Delete(f.clone()));
                    }
                }
                steps.push(Step::Forget(row.kit.clone()));
            }
            "waiting" | "installing" => {
                if let Some(f) = ready(&target) {
                    steps.push(Step::Installed {
                        kit: row.kit.clone(),
                        folder: target,
                        bytes: f.bytes,
                    });
                } else if state.installing.as_deref() == Some(target.as_str()) {
                    // Under way.
                } else if row.state == "installing"
                    && let Some(f) = state.failed.as_ref().filter(|f| f.folder == target)
                {
                    steps.push(Step::Failed {
                        kit: row.kit.clone(),
                        error: f.message.clone(),
                    });
                } else if !starting {
                    // Waiting, or an installation the controller forgot (it restarted).
                    starting = true;
                    steps.push(Step::Install(row.kit.clone()));
                }
            }
            _ => {}
        }
    }
    // What nobody uses: installations that did not end, older versions, uninstalled kits.
    for f in &state.folders {
        if state.installing.as_deref() == Some(f.folder.as_str()) {
            continue;
        }
        let used = rows.iter().any(|r| {
            r.state != "removing"
                && (r.folder.as_deref() == Some(f.folder.as_str())
                    // Just installed (and recorded by a step above), or to install again over.
                    || format!("{}-{}", r.kit, r.version) == f.folder
                        && matches!(r.state.as_str(), "waiting" | "installing")
                    || r.previous.as_deref() == Some(f.folder.as_str())
                        && r.replaced_at.is_some_and(|at| now - at < KEEP_REPLACED))
        });
        let removing = rows
            .iter()
            .any(|r| r.state == "removing" && [&r.folder, &r.previous].contains(&&Some(f.folder.clone())));
        if !used && !removing {
            steps.push(Step::Delete(f.folder.clone()));
        }
    }
    steps
}

/// Moves the kits along once. Returns whether something is still under way.
pub async fn advance(db: &Db, client: &SandboxClient) -> Result<bool, Error> {
    let mut tx = db.system().begin().await.map_err(db_err)?;
    // One worker at a time.
    let mine: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended('bragnan.kits', 0))")
            .fetch_one(&mut *tx)
            .await
            .map_err(db_err)?;
    if !mine {
        return Ok(true);
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT kit, version, folder, state, error, bytes, previous, replaced_at, updated_at
         FROM instance_kits ORDER BY updated_at, kit FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(db_err)?;
    let state = client.kits().await?;
    for step in plan(&rows, &state, OffsetDateTime::now_utc()) {
        match step {
            Step::Install(kit) => {
                let Some(k) = find(&kit) else { continue };
                // One that the sandbox forgot, because it restarted, is started again a few times only.
                let key = format!("kit:{}", k.folder());
                let asked = rows.iter().any(|r| r.kit == kit && r.state == "waiting");
                if asked {
                    tries::forget(db.system(), &key).await?;
                } else if !tries::may(db.system(), &key).await? {
                    let over = tries::stopped(db.system()).await?.iter().any(|t| t.key == key);
                    if over {
                        sqlx::query(
                            "UPDATE instance_kits SET state = 'failed', error = $2, updated_at = now() WHERE kit = $1",
                        )
                        .bind(&kit)
                        .bind("The sandbox stopped each time this kit was being installed.")
                        .execute(&mut *tx)
                        .await
                        .map_err(db_err)?;
                    }
                    continue;
                }
                tries::begin(db.system(), &key, tries::SOON).await?;
                let started = client.install_kit(&k.recipe()).await;
                let (state, error) = match &started {
                    Ok(()) => ("installing", None),
                    // Another installation is under way: it waits its turn.
                    Err(e) if e.kind == ErrorKind::RateLimited => ("waiting", None),
                    Err(e) => ("failed", Some(e.message.chars().take(600).collect::<String>())),
                };
                sqlx::query(
                    "UPDATE instance_kits SET state = $2, error = $3, updated_at = now() WHERE kit = $1",
                )
                .bind(&kit)
                .bind(state)
                .bind(error)
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
            }
            Step::Installed { kit, folder, bytes } => {
                sqlx::query(
                    "UPDATE instance_kits SET state = 'ready', error = NULL, bytes = $3,
                         previous = CASE WHEN folder IS DISTINCT FROM $2 THEN folder ELSE previous END,
                         replaced_at = CASE WHEN folder IS DISTINCT FROM $2 AND folder IS NOT NULL THEN now()
                                            WHEN folder IS DISTINCT FROM $2 THEN NULL ELSE replaced_at END,
                         folder = $2, updated_at = now()
                     WHERE kit = $1",
                )
                .bind(&kit)
                .bind(&folder)
                .bind(i64::try_from(bytes).unwrap_or(i64::MAX))
                .execute(&mut *tx)
                .await
                .map_err(db_err)?;
                tries::worked(db.system(), &format!("kit:{folder}")).await?;
                tracing::info!(kit, folder, "a kit is ready");
            }
            Step::Failed { kit, error } => {
                sqlx::query("UPDATE instance_kits SET state = 'failed', error = $2, updated_at = now() WHERE kit = $1")
                    .bind(&kit)
                    .bind(error.chars().take(600).collect::<String>())
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
            }
            Step::Delete(folder) => {
                if let Err(e) = client.remove_kit(&folder).await {
                    tracing::warn!(folder, error = %e.message, "a kit's folder was not deleted");
                }
            }
            Step::Forget(kit) => {
                sqlx::query("DELETE FROM instance_kits WHERE kit = $1")
                    .bind(&kit)
                    .execute(&mut *tx)
                    .await
                    .map_err(db_err)?;
            }
        }
    }
    // A replaced folder that was deleted is forgotten.
    sqlx::query(
        "UPDATE instance_kits SET previous = NULL, replaced_at = NULL
         WHERE replaced_at < now() - make_interval(secs => $1)",
    )
    .bind(KEEP_REPLACED.as_seconds_f64())
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM instance_kits WHERE state IN ('waiting', 'installing', 'removing'))",
    )
    .fetch_one(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(pending)
}

/// Runs in the worker: installs, updates and deletes kits as administrators asked, also after the
/// controller or Bragnan restarted.
pub async fn follow(db: Db, client: Option<SandboxClient>, shutdown: CancellationToken) {
    let Some(client) = client else { return };
    // Once more after the last step, to delete what a failed installation left.
    let mut settling = false;
    let mut errors = 0u32;
    while !shutdown.is_cancelled() {
        // The controller starts a container to look at the kits: only when there is something to do.
        let work = has_work(&db).await;
        if !work && !settling {
            tokio::select! {
                () = shutdown.cancelled() => {}
                () = tokio::time::sleep(REST) => {}
                () = asked(&db) => {}
            }
            continue;
        }
        settling = work;
        let wait = match advance(&db, &client).await {
            Ok(_) => {
                errors = 0;
                FOLLOW_EVERY
            }
            // The workshop is off, or its image is being downloaded.
            Err(e) => {
                tracing::debug!(error = %e.message, "the kits did not move");
                errors = (errors + 1).min(6);
                (FOLLOW_EVERY * 2u32.pow(errors)).min(REST)
            }
        };
        tokio::select! {
            () = shutdown.cancelled() => {}
            () = tokio::time::sleep(wait) => {}
            () = asked(&db) => {}
        }
    }
}

async fn has_work(db: &Db) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM instance_kits WHERE state IN ('waiting', 'installing', 'removing')
                            OR replaced_at < now() - make_interval(secs => $1))",
    )
    .bind(KEEP_REPLACED.as_seconds_f64())
    .fetch_one(db.system())
    .await
    .unwrap_or(false)
}

/// Returns as soon as an administrator asks for something, checked every few seconds.
async fn asked(db: &Db) {
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let fresh: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM instance_kits
                            WHERE state IN ('waiting', 'removing') AND updated_at > now() - interval '6 seconds')",
        )
        .fetch_one(db.system())
        .await
        .unwrap_or(false);
        if fresh {
            return;
        }
    }
}

/// What the assistant is told of the kits, in the description of the workshop's tools.
pub fn brief(installed: &[(&'static Kit, String)]) -> Option<String> {
    if installed.is_empty() {
        return None;
    }
    let mut text = String::from(
        "Kits installed for everyone, read-only in the workshop (their programs are on the PATH; \
         each one's folder is in $KIT_<NAME>, e.g. $KIT_DATA/bin/python):",
    );
    for (kit, _) in installed {
        text.push_str(&format!("\n- {} ({}): {}", kit.id, kit.commands, kit.about));
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bragnan_sandbox::kits::{Failure, Folder};

    fn row(kit: &str, version: &str, folder: Option<&str>, state: &str) -> Row {
        Row {
            kit: kit.into(),
            version: version.into(),
            folder: folder.map(Into::into),
            state: state.into(),
            error: (state == "failed").then(|| "no".into()),
            bytes: None,
            previous: None,
            replaced_at: None,
            updated_at: OffsetDateTime::UNIX_EPOCH,
        }
    }

    fn folder(name: &str, ready: bool) -> Folder {
        Folder {
            folder: name.into(),
            ready,
            bytes: 10,
        }
    }

    #[test]
    fn the_installer_offers_every_kit_in_order() {
        let script = include_str!("../../../deploy/install/install.sh");
        let line = script
            .lines()
            .find_map(|l| l.strip_prefix("KITS=\""))
            .and_then(|l| l.strip_suffix('"'))
            .unwrap_or_else(|| panic!("no KITS= line in the installer"));
        let ids: Vec<&str> = catalog().iter().map(|k| k.id.as_str()).collect();
        assert_eq!(line.split(' ').collect::<Vec<_>>(), ids);
        // Its question numbers them up to this count.
        assert!(script.contains(&format!("[ \"$n\" -le {} ]", ids.len())));
    }

    #[test]
    fn the_catalog_is_complete_and_checked() {
        let all = catalog();
        assert!(all.len() >= 15);
        for k in all {
            let recipe = k.recipe();
            assert!(bragnan_sandbox::kits::valid_folder(&recipe.folder()), "{}", k.id);
            assert!(
                k.packages.iter().all(|p| p.contains('=')),
                "{}: fixed versions",
                k.id
            );
            assert!(
                !k.platforms.is_empty() && k.disk_mb > 0 && k.memory_mb >= 512,
                "{}",
                k.id
            );
            assert!(!k.licenses.is_empty() && !k.about.is_empty(), "{}", k.id);
            for skill in &k.skills {
                let s = crate::shipped_skills::all().get(skill);
                assert!(s.is_some(), "{}: skill {skill} is not in skills/", k.id);
                assert_eq!(s.map(|s| s.origin["kit"].as_str()), Some(Some(k.id.as_str())));
            }
        }
        assert!(find("medicine").is_some_and(|k| k.medical));
    }

    #[test]
    fn one_installation_at_a_time_then_the_folder_in_use() {
        let rows = [
            row("data", "1", None, "waiting"),
            row("maths", "1", None, "waiting"),
        ];
        let empty = KitsState::default();
        let now = OffsetDateTime::now_utc();
        assert_eq!(plan(&rows, &empty, now), [Step::Install("data".into())]);

        let busy = KitsState {
            installing: Some("data-1".into()),
            folders: vec![folder("data-1", false)],
            ..KitsState::default()
        };
        let rows = [
            row("data", "1", None, "installing"),
            row("maths", "1", None, "waiting"),
        ];
        assert!(plan(&rows, &busy, now).is_empty());

        let done = KitsState {
            folders: vec![folder("data-1", true)],
            ..KitsState::default()
        };
        assert_eq!(
            plan(&rows, &done, now),
            [
                Step::Installed {
                    kit: "data".into(),
                    folder: "data-1".into(),
                    bytes: 10
                },
                Step::Install("maths".into())
            ]
        );
    }

    #[test]
    fn a_failure_is_recorded_and_the_old_version_kept() {
        let mut updating = row("data", "2", Some("data-1"), "installing");
        updating.previous = None;
        let state = KitsState {
            folders: vec![folder("data-1", true)],
            failed: Some(Failure {
                folder: "data-2".into(),
                message: "nothing provides x".into(),
            }),
            ..KitsState::default()
        };
        assert_eq!(
            plan(&[updating], &state, OffsetDateTime::now_utc()),
            [Step::Failed {
                kit: "data".into(),
                error: "nothing provides x".into()
            }]
        );
    }

    #[test]
    fn what_nobody_uses_is_deleted_and_a_replaced_folder_kept_an_hour() {
        let now = OffsetDateTime::now_utc();
        let mut updated = row("data", "2", Some("data-2"), "ready");
        updated.previous = Some("data-1".into());
        updated.replaced_at = Some(now - time::Duration::minutes(5));
        let state = KitsState {
            folders: vec![
                folder("data-1", true),
                folder("data-2", true),
                folder("maths-1", false),
                folder("astronomy-1", true),
            ],
            ..KitsState::default()
        };
        assert_eq!(
            plan(std::slice::from_ref(&updated), &state, now),
            [Step::Delete("maths-1".into()), Step::Delete("astronomy-1".into())]
        );
        updated.replaced_at = Some(now - time::Duration::hours(2));
        assert!(plan(&[updated], &state, now).contains(&Step::Delete("data-1".into())));

        let removing = row("data", "2", Some("data-2"), "removing");
        let state = KitsState {
            folders: vec![folder("data-2", true)],
            ..KitsState::default()
        };
        assert_eq!(
            plan(&[removing], &state, now),
            [Step::Delete("data-2".into()), Step::Forget("data".into())]
        );
    }

    #[test]
    fn fit_says_why() {
        let kit = find("data").unwrap_or_else(|| panic!("no data kit"));
        let room = |free_gb: u64, mem: u64| Room {
            free_bytes: Some(free_gb << 30),
            workshop_memory_mb: Some(mem),
            keep_free_bytes: 5 << 30,
        };
        if !kit.runs_here() {
            return;
        }
        assert_eq!(fit(kit, room(100, 4096), false), (Fit::Good, vec![]));
        // About 2 GB for the kit, 5 kept free, 3 for the installation itself.
        assert_eq!(fit(kit, room(9, 4096), false), (Fit::No, vec![FitReason::Disk]));
        assert_eq!(
            fit(kit, room(12, 4096), false),
            (Fit::Tight, vec![FitReason::DiskTight])
        );
        assert_eq!(
            fit(kit, room(100, 512), false),
            (Fit::Tight, vec![FitReason::Memory])
        );
        // Installed, the disk no longer matters.
        assert_eq!(fit(kit, room(1, 4096), true), (Fit::Good, vec![]));
    }
}
