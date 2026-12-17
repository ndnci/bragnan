//! What the API uses to talk to the manager.

use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url, reqwest};

use crate::{Action, Job, Status};

#[derive(Clone)]
pub struct ManagerClient {
    url: Url,
    token: Secret<String>,
}

impl ManagerClient {
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Option<Self> {
        let m = cfg.manager.as_ref()?;
        Some(Self {
            url: bragnan_net::validate_url(&m.url).ok()?,
            token: m.token.clone(),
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
        body: Option<&Action>,
    ) -> Result<reqwest::Response, Error> {
        let url = self.url.join(path).map_err(|_| Self::unavailable())?;
        // Set by the administrator and usually on the internal network, so it may be private.
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, Duration::from_secs(30))
            .await
            .map_err(|_| Self::unavailable())?;
        let mut req = client.request(method, url).bearer_auth(self.token.expose());
        if let Some(b) = body {
            req = req.json(b);
        }
        req.send().await.map_err(|_| Self::unavailable())
    }

    pub async fn status(&self) -> Result<Status, Error> {
        let res = self.send(reqwest::Method::GET, "/v1/status", None).await?;
        if !res.status().is_success() {
            return Err(Self::unavailable());
        }
        res.json().await.map_err(|_| Self::unavailable())
    }

    pub async fn start(&self, action: &Action) -> Result<Job, Error> {
        let res = self.send(reqwest::Method::POST, "/v1/jobs", Some(action)).await?;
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
        let res = self.send(reqwest::Method::GET, "/v1/jobs/log", None).await?;
        if !res.status().is_success() {
            return Err(Self::unavailable());
        }
        res.text().await.map_err(|_| Self::unavailable())
    }
}
