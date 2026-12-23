//! Images downloaded only when a feature is turned on: the browser's (ADR-0028), the app build's
//! (ADR-0032) and the workshop's (ADR-0090) are large, and an instance pays only for what it uses.
//! The controller knows their names from the start; an administrator turning a feature on has its
//! image pulled, turning it off has it removed (ADR-0045).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::docker::{Docker, DockerError};
use crate::fit::ROOM_FOR_IMAGE;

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
}

/// An image pulled and removed on request.
#[derive(Debug)]
pub struct OnDemandImage {
    pub image: String,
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
            status: Mutex::new(ImageStatus { state, error: None }),
            failures: Mutex::default(),
        }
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
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = ImageStatus { state, error };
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
                        *s = ImageStatus {
                            state: ImageState::Downloading,
                            error: None,
                        };
                        drop(s);
                        self.spawn_pull(docker.clone());
                        return self.status();
                    }
                }
            }
            match docker.image_exists(&self.image).await {
                Ok(true) => self.status(),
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
            let pulled = docker.pull_within(&me.image, PULL_TIMEOUT).await;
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
