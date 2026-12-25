//! What the API uses to talk to the manager.

use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url, reqwest};

use crate::{Action, Held, Job, Keep, Order, Status, Use};

/// For what the manager answers at once.
const SOON: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct ManagerClient {
    url: Url,
    token: Secret<String>,
}

impl ManagerClient {
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Option<Self> {
        let m = cfg.manager.as_ref()?;
        Self::new(&m.url, m.token.clone())
    }

    pub fn new(url: &str, token: Secret<String>) -> Option<Self> {
        Some(Self {
            url: bragnan_net::validate_url(url).ok()?,
            token,
        })
    }

    fn unavailable() -> Error {
        Error::new(
            ErrorKind::Unavailable,
            "The manager does not answer. It may be restarting.",
        )
    }

    async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Order>,
        patience: Duration,
    ) -> Result<reqwest::Response, Error> {
        let url = self.url.join(path).map_err(|_| Self::unavailable())?;
        // Set by the administrator and usually on the internal network, so it may be private.
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, patience)
            .await
            .map_err(|_| Self::unavailable())?;
        let mut req = client.request(method, url).bearer_auth(self.token.expose());
        if let Some(b) = body {
            req = req.json(b);
        }
        req.send().await.map_err(|_| Self::unavailable())
    }

    pub async fn status(&self) -> Result<Status, Error> {
        let res = self.send(reqwest::Method::GET, "/v1/status", None, SOON).await?;
        if !res.status().is_success() {
            return Err(Self::unavailable());
        }
        res.json().await.map_err(|_| Self::unavailable())
    }

    /// What the machine and its containers use now. A manager older than this has no answer.
    pub async fn usage(&self) -> Result<Use, Error> {
        let res = self.send(reqwest::Method::GET, "/v1/use", None, SOON).await?;
        if !res.status().is_success() {
            return Err(Self::unavailable());
        }
        res.json().await.map_err(|_| Self::unavailable())
    }

    /// What Docker and the backups take on the disk. A manager older than this has no answer.
    pub async fn held(&self) -> Result<Held, Error> {
        let patience = crate::disk::PATIENCE + SOON;
        let res = self
            .send(reqwest::Method::GET, "/v1/disk", None, patience)
            .await?;
        if !res.status().is_success() {
            return Err(Self::unavailable());
        }
        res.json().await.map_err(|_| Self::unavailable())
    }

    /// `keep`: which backups stay, for an action that makes one; `None` leaves the installer's.
    pub async fn start(&self, action: &Action, keep: Option<Keep>) -> Result<Job, Error> {
        let order = Order {
            action: action.clone(),
            keep,
        };
        let res = self
            .send(reqwest::Method::POST, "/v1/jobs", Some(&order), SOON)
            .await?;
        match res.status().as_u16() {
            202 => res.json().await.map_err(|_| Self::unavailable()),
            409 => Err(Error::new(
                ErrorKind::Conflict,
                "Something is already being installed, updated or backed up.",
            )),
            _ => {
                tracing::error!(status = %res.status(), "the manager refused a job");
                Err(Self::unavailable())
            }
        }
    }

    /// What the installer said during the last job.
    pub async fn log(&self) -> Result<String, Error> {
        let res = self
            .send(reqwest::Method::GET, "/v1/jobs/log", None, SOON)
            .await?;
        if !res.status().is_success() {
            return Err(Self::unavailable());
        }
        res.text().await.map_err(|_| Self::unavailable())
    }
}
