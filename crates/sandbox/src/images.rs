//! Images downloaded only when a feature is turned on: the browser's (ADR-0028), the app build's
//! (ADR-0032) and the workshop's (ADR-0090) are large, and an instance pays only for what it uses.
//! The controller knows their names from the start; an administrator turning a feature on has its
//! image pulled, turning it off has it removed (ADR-0045).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::docker::{Docker, DockerError};
use crate::fit::ROOM_FOR_IMAGE;
use crate::pull::Pull;

/// Time allowed for pulling a large image on a slow connection.
const PULL_TIMEOUT: Duration = Duration::from_secs(3600);

/// How long an image that could not be pulled waits before it is pulled again by itself. After the
/// last, it is only pulled when an administrator asks ([`OnDemandImage::forget_failures`], or turning
/// the feature off and on), or when the controller restarts.
const AGAIN: [Duration; 3] = [
    Duration::from_secs(3600),
    Duration::from_secs(6 * 3600),
    Duration::from_secs(24 * 3600),
];

/// Where an on-demand image stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageState {
    /// Not on this host.
    Absent,
    /// Being pulled.
    Downloading,
    /// On this host: the feature works.
    Ready,
    /// The last pull failed (see the error).
    Failed,
    /// Not pulled: the server's disk is nearly full.
    NoRoom,
}

/// What [`OnDemandImage::status`] reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageStatus {
    pub state: ImageState,
    /// Why the last pull or removal failed, as the engine said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// How far its download is, while the engine says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<Pull>,
}

impl ImageStatus {
    pub fn of(state: ImageState, error: Option<String>) -> Self {
        Self {
            state,
            error,
            pull: None,
        }
    }
}

/// An image made on this server from another one: what it holds may be used here, not given to others.
#[derive(Debug, Clone)]
pub struct Made {
    /// The image it starts from.
    pub from: String,
    /// What is run in it, as root, with the engine's ordinary network.
    pub script: &'static str,
    /// The variables the image has besides those of the first one.
    pub env: &'static [(&'static str, &'static str)],
    /// How long before it is made again, to have what was published since.
    pub renewed: Duration,
}

/// What the images made here are found by: it holds the name each was made under.
const MADE: &str = "bragnan.made";
/// Unpacking Google Chrome's package takes 1 GB for a few seconds, whatever dpkg is asked: less than Chrome itself.
const MAKING_MEMORY: i64 = 3 << 29;
const MAKING_TIMEOUT: Duration = Duration::from_secs(1800);

/// Google Chrome, put by Google's own package beside Chromium in the image of the complete browser (ADR-0153).
/// Its license lets a server install it and does not let Bragnan give it away. Without the packages Debian adds
/// for a desktop, but for the certificates the download is checked with.
pub const CHROME: &str = "echo 'APT::Install-Recommends \"false\";' >/etc/apt/apt.conf.d/99bragnan \
     && apt-get update && apt-get install -y ca-certificates \
     && cd /opt/bragnan-browser && node node_modules/playwright-core/cli.js install chrome \
     && rm -rf /var/lib/apt/lists/* /var/cache/apt/archives/*.deb \
     && test -x /opt/google/chrome/chrome";
/// A browser that opens pages nobody checked is not kept for long.
pub const CHROME_RENEWED: Duration = Duration::from_secs(14 * 24 * 3600);

/// An image pulled and removed on request.
#[derive(Debug)]
pub struct OnDemandImage {
    pub image: String,
    /// `None`: it is pulled as it is.
    made: Option<Made>,
    /// Being made again, while the one there still serves.
    renewing: AtomicBool,
    status: Mutex<ImageStatus>,
    /// Pulls that failed in a row, and when the last did.
    failures: Mutex<(usize, Option<Instant>)>,
}

impl OnDemandImage {
    /// The image, ready when the engine already has it.
    pub async fn new(docker: &Docker, image: String) -> Result<Self, DockerError> {
        let present = docker.image_exists(&image).await?;
        Ok(Self::with_state(
            image,
            if present {
                ImageState::Ready
            } else {
                ImageState::Absent
            },
        ))
    }

    pub fn with_state(image: String, state: ImageState) -> Self {
        Self {
            image,
            made: None,
            renewing: AtomicBool::new(false),
            status: Mutex::new(ImageStatus::of(state, None)),
            failures: Mutex::default(),
        }
    }

    /// The same, made on this server instead of pulled.
    #[must_use]
    pub fn made(mut self, made: Made) -> Self {
        self.made = Some(made);
        self
    }

    /// Lets the next call pull again at once, however many times it failed.
    pub fn forget_failures(&self) {
        *self.failures.lock().unwrap_or_else(PoisonError::into_inner) = (0, None);
    }

    fn pull_failed(&self, why: String) {
        let mut f = self.failures.lock().unwrap_or_else(PoisonError::into_inner);
        *f = (f.0 + 1, Some(Instant::now()));
        drop(f);
        self.set(ImageState::Failed, Some(why));
    }

    /// Whether a pull that failed may be tried again now.
    fn may_pull(&self) -> bool {
        match *self.failures.lock().unwrap_or_else(PoisonError::into_inner) {
            (_, None) | (0, _) => true,
            (n, Some(at)) => AGAIN.get(n - 1).is_some_and(|wait| at.elapsed() >= *wait),
        }
    }

    pub fn status(&self) -> ImageStatus {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn ready(&self) -> bool {
        self.status().state == ImageState::Ready
    }

    /// Why what needs this image cannot work now, or `None` when it can. `what` names it at the
    /// start of a sentence, `turned_on` says what has it downloaded.
    pub fn missing(&self, what: &str, turned_on: &str) -> Option<String> {
        let why = match self.status().state {
            ImageState::Ready => return None,
            ImageState::Absent => format!(
                "is not on this server yet: it is downloaded when an administrator turns {turned_on} on, \
                 which takes a few minutes."
            ),
            ImageState::Downloading => {
                "is being downloaded to this server, which takes a few minutes. Try again then.".into()
            }
            ImageState::Failed => format!(
                "could not be downloaded to this server. An administrator can see why, and try again, where \
                 {turned_on} is turned on."
            ),
            ImageState::NoRoom => {
                "was not downloaded: this server's disk is nearly full. An administrator has to make room."
                    .into()
            }
        };
        Some(format!("{what} {why}"))
    }

    fn set(&self, state: ImageState, error: Option<String>) {
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = ImageStatus::of(state, error);
    }

    /// Where its download is; nothing between two of its steps. One made again while the old one serves is not
    /// something people wait for.
    fn pulling(&self, pull: Option<Pull>) {
        let mut s = self.status.lock().unwrap_or_else(PoisonError::into_inner);
        if s.state == ImageState::Downloading {
            s.pull = pull;
        }
    }

    /// Wants the image on this host (`on`) or not. A pull runs in the background and the call
    /// returns at once; asking again while it runs changes nothing. A removal is done before
    /// returning; the engine refuses it while a build uses the image, and the next call retries.
    pub async fn want(self: &Arc<Self>, docker: &Docker, on: bool) -> ImageStatus {
        if on {
            {
                let mut s = self.status.lock().unwrap_or_else(PoisonError::into_inner);
                match s.state {
                    ImageState::Downloading => return s.clone(),
                    // Removed by hand meanwhile? Then pull it again.
                    ImageState::Ready => {}
                    ImageState::Failed if !self.may_pull() => return s.clone(),
                    ImageState::Absent | ImageState::Failed | ImageState::NoRoom => {
                        *s = ImageStatus::of(ImageState::Downloading, None);
                        drop(s);
                        self.spawn_pull(docker.clone());
                        return self.status();
                    }
                }
            }
            match docker.image_exists(&self.image).await {
                Ok(true) => {
                    self.renew_when_old(docker).await;
                    self.status()
                }
                Ok(false) if !self.may_pull() => self.status(),
                Ok(false) => {
                    self.set(ImageState::Downloading, None);
                    self.spawn_pull(docker.clone());
                    self.status()
                }
                Err(_) => self.status(),
            }
        } else {
            if self.status().state == ImageState::Downloading {
                // The pull finishes first; the next call removes the image.
                return self.status();
            }
            self.forget_failures();
            self.remove_replaced(docker).await;
            match docker.remove_image(&self.image).await {
                Ok(()) | Err(DockerError::Refused { status: 404, .. }) => {
                    tracing::info!(image = %self.image, "removed the on-demand image");
                    self.set(ImageState::Absent, None);
                }
                Err(e) => {
                    tracing::warn!(image = %self.image, error = %e, "could not remove the on-demand image");
                    let state = if docker.image_exists(&self.image).await.unwrap_or(true) {
                        ImageState::Ready
                    } else {
                        ImageState::Absent
                    };
                    self.set(state, Some(e.to_string()));
                }
            }
            self.status()
        }
    }

    fn spawn_pull(self: &Arc<Self>, docker: Docker) {
        let me = self.clone();
        tokio::spawn(async move {
            // Never the download that fills the server's disk. An image already here needs nothing.
            let free = docker.free_bytes().await;
            if free.is_some_and(|f| f < ROOM_FOR_IMAGE)
                && !docker.image_exists(&me.image).await.unwrap_or(false)
            {
                tracing::warn!(image = %me.image, free, needed = ROOM_FOR_IMAGE, "not enough disk for an on-demand image");
                me.set(ImageState::NoRoom, None);
                return;
            }
            tracing::info!(image = %me.image, "pulling an on-demand image");
            let pulled = match &me.made {
                None => {
                    let told = |now| me.pulling(Some(now));
                    docker.pull_within(&me.image, PULL_TIMEOUT, &told).await
                }
                Some(made) => me.make(&docker, made).await,
            };
            // The engine may report success without the image (a stream cut short): check.
            let present = docker.image_exists(&me.image).await.unwrap_or(false);
            match (pulled, present) {
                (Ok(()), true) => {
                    tracing::info!(image = %me.image, "on-demand image ready");
                    me.forget_failures();
                    me.set(ImageState::Ready, None);
                }
                // A host without the registry, whose administrator loaded the image by hand.
                (Err(e), true) => {
                    tracing::info!(image = %me.image, error = %e, "the registry did not give the on-demand image, already on this host");
                    me.set(ImageState::Ready, None);
                }
                (Err(e), false) => {
                    tracing::warn!(image = %me.image, error = %e, "could not pull an on-demand image");
                    me.pull_failed(e.to_string());
                }
                (Ok(()), false) => {
                    tracing::warn!(image = %me.image, "the pull ended without the image");
                    me.pull_failed("The download ended without the image.".into());
                }
            }
        });
    }
}

/// Why an installation failed, in words an administrator can act on; everything it said goes to the log.
async fn why_it_ended(docker: &Docker, id: &str, status: i64) -> String {
    let said = docker.said(id, 40).await.unwrap_or_default();
    tracing::warn!(status, said = %said, "an image could not be made");
    if docker
        .inspect(id)
        .await
        .is_ok_and(|c| c["State"]["OOMKilled"] == true)
    {
        return format!(
            "the installation needs more than {} MB of memory",
            MAKING_MEMORY >> 20
        );
    }
    // Those of apt and curl name the cause; what comes after them only says that it failed.
    let lines = || said.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines()
        .find(|l| l.starts_with("E: ") || l.starts_with("curl: ("))
        .or_else(|| lines().next_back())
        .unwrap_or_default();
    format!("the installation ended with status {status}: {line}")
        .trim_end_matches(": ")
        .to_owned()
}

impl OnDemandImage {
    /// Makes the image: the one it starts from, a container of it that runs the script, and what that
    /// container holds in the end.
    async fn make(&self, docker: &Docker, made: &Made) -> Result<(), DockerError> {
        let had = docker.image_exists(&made.from).await?;
        if !had {
            let told = |now| self.pulling(Some(now));
            docker.pull_within(&made.from, PULL_TIMEOUT, &told).await?;
            self.pulling(None);
        }
        let first = docker.inspect_image(&made.from).await?;
        let config = &first["Config"];
        // Not gVisor's: what is written there does not leave it. What runs is Debian's and Google's installer,
        // before any page is opened.
        let spec = json!({
            "Image": made.from,
            "User": "0:0",
            "Entrypoint": ["sh", "-ec"],
            "Cmd": [made.script],
            "Labels": { "bragnan.sandbox": "run", "bragnan.sandbox.kind": "image" },
            "HostConfig": {
                "Memory": MAKING_MEMORY,
                "PidsLimit": 512,
                "CpuShares": crate::fit::CPU_SHARES,
                "OomScoreAdj": crate::fit::OOM_SCORE,
                "SecurityOpt": ["no-new-privileges"],
                "CapDrop": ["ALL"],
                "CapAdd": ["CHOWN", "DAC_OVERRIDE", "FOWNER", "FSETID", "SETGID", "SETUID"],
            },
        });
        let name = format!("bragnan-img-{}", uuid::Uuid::new_v4().simple());
        let id = docker.create(&name, &spec).await?;
        let kept = async {
            docker.start(&id).await?;
            let status = docker.wait(&id, MAKING_TIMEOUT).await?;
            if status != 0 {
                return Err(DockerError::NotMade(why_it_ended(docker, &id, status).await));
            }
            let mut changes = vec![
                format!("USER {}", config["User"].as_str().unwrap_or("65534:65534")),
                format!("ENTRYPOINT {}", config["Entrypoint"]),
                "CMD []".to_owned(),
                // The marks of the container that made it are not those of the browsers started from it.
                format!(
                    "LABEL {MADE}={} bragnan.sandbox= bragnan.sandbox.kind=",
                    self.image
                ),
            ];
            changes.extend(made.env.iter().map(|(k, v)| format!("ENV {k}={v}")));
            docker.commit(&id, &self.image, &changes).await
        }
        .await;
        if let Err(e) = docker.remove(&id).await {
            tracing::warn!(error = %e, "the container that made an image was not removed");
        }
        if !had && let Err(e) = docker.remove_image(&made.from).await {
            tracing::debug!(error = %e, "the image another one was made from stays");
        }
        self.remove_replaced(docker).await;
        kept
    }

    /// Those made before under the same name, which they lost to this one. One that a browser still uses goes the
    /// next time. Those of another version are the installer's to remove, or another instance's.
    async fn remove_replaced(&self, docker: &Docker) {
        if self.made.is_none() {
            return;
        }
        let old = docker
            .replaced_images(&format!("{MADE}={}", self.image), &self.image)
            .await;
        for id in old.unwrap_or_default() {
            if let Err(e) = docker.remove_image(&id).await {
                tracing::debug!(error = %e, "an image made earlier stays for now");
            }
        }
    }

    /// Makes an old image again in the background; the one there serves meanwhile, and stays if that fails.
    async fn renew_when_old(self: &Arc<Self>, docker: &Docker) {
        let Some(made) = &self.made else { return };
        let Ok(image) = docker.inspect_image(&self.image).await else {
            return;
        };
        let old = image["Created"]
            .as_str()
            .and_then(|t| time::OffsetDateTime::parse(t, &time::format_description::well_known::Rfc3339).ok())
            .is_some_and(|t| time::OffsetDateTime::now_utc() - t > made.renewed);
        if !old || !self.may_pull() || self.renewing.swap(true, Ordering::SeqCst) {
            return;
        }
        let (me, docker, made) = (self.clone(), docker.clone(), made.clone());
        tokio::spawn(async move {
            match me.make(&docker, &made).await {
                Ok(()) => me.forget_failures(),
                Err(e) => {
                    tracing::warn!(image = %me.image, error = %e, "could not renew an image made here");
                    let mut f = me.failures.lock().unwrap_or_else(PoisonError::into_inner);
                    *f = (f.0 + 1, Some(Instant::now()));
                }
            }
            me.renewing.store(false, Ordering::SeqCst);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_image_says_what_is_going_on() {
        let said = |state| {
            OnDemandImage::with_state("browser:1".into(), state).missing("The browser's image", "the browser")
        };
        assert_eq!(said(ImageState::Ready), None);
        for (state, words) in [
            (ImageState::Absent, "when an administrator turns the browser on"),
            (ImageState::Downloading, "is being downloaded"),
            (ImageState::Failed, "could not be downloaded"),
            (ImageState::NoRoom, "disk is nearly full"),
        ] {
            let text = said(state).unwrap_or_default();
            assert!(
                text.starts_with("The browser's image ") && text.contains(words),
                "{text}"
            );
        }
    }
}
