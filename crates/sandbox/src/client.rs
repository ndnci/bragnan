//! What the worker uses to ask the controller for a run. The controller's address is set by the
//! administrator (`BRAGNAN_SANDBOX_URL`), usually on the internal network, so it may be private;
//! the request still goes through the egress guard (no cloud metadata, no redirects).

use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url};
use serde_json::Value;

use crate::{MAX_TIMEOUT, RunRequest, RunResult};

#[derive(Clone)]
pub struct SandboxClient {
    url: Url,
    token: Secret<String>,
    internet: bool,
}

impl std::fmt::Debug for SandboxClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxClient")
            .field("url", &self.url.as_str())
            .finish_non_exhaustive()
    }
}

/// Health as reported by the controller.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Health {
    pub engine: bool,
    pub isolation: String,
    pub free_slots: u64,
    /// Whether runs may ask for network.
    #[serde(default)]
    pub network: bool,
}

impl SandboxClient {
    /// The client of the configured controller, if any (an invalid address is logged).
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Option<Self> {
        let sb = cfg.sandbox.as_ref()?;
        match Self::new(&sb.url, sb.token.clone()) {
            Ok(c) => Some(c.with_internet(sb.internet)),
            Err(e) => {
                tracing::error!(error = %e.message, "code sandbox unavailable");
                None
            }
        }
    }

    pub fn new(url: &str, token: Secret<String>) -> Result<Self, Error> {
        let url = bragnan_net::validate_url(url)
            .map_err(|_| Error::new(ErrorKind::Internal, "BRAGNAN_SANDBOX_URL is not a valid URL"))?;
        Ok(SandboxClient {
            url,
            token,
            internet: false,
        })
    }

    /// Whether runs with internet access are offered (the controller decides where they go).
    pub fn with_internet(mut self, internet: bool) -> Self {
        self.internet = internet;
        self
    }

    pub fn internet(&self) -> bool {
        self.internet
    }

    fn endpoint(&self, path: &str) -> Result<Url, Error> {
        self.url
            .join(path)
            .map_err(|_| Error::new(ErrorKind::Internal, "invalid sandbox address"))
    }

    fn unavailable() -> Error {
        Error::new(ErrorKind::Unavailable, "The code sandbox is not reachable.")
    }

    /// Runs a program; the error message is safe to show.
    pub async fn run(&self, req: &RunRequest) -> Result<RunResult, Error> {
        let url = self.endpoint("v1/runs")?;
        // The run's own limit, the queue and the container's start and stop.
        let limit = u64::from(
            req.timeout_secs
                .unwrap_or(crate::DEFAULT_TIMEOUT)
                .min(MAX_TIMEOUT),
        );
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, Duration::from_secs(limit + 90))
            .await
            .map_err(|_| Self::unavailable())?;
        let res = client
            .post(url)
            .bearer_auth(self.token.expose())
            .json(req)
            .send()
            .await
            .map_err(|_| Self::unavailable())?;
        let status = res.status().as_u16();
        let body: Value = res.json().await.map_err(|_| Self::unavailable())?;
        let message = || {
            body["error"]
                .as_str()
                .unwrap_or("The sandbox could not run the program.")
                .chars()
                .take(300)
                .collect::<String>()
        };
        match status {
            200 => serde_json::from_value(body.clone()).map_err(|_| Self::unavailable()),
            422 => Err(Error::new(ErrorKind::Validation, message())),
            429 => Err(Error::new(ErrorKind::RateLimited, message())),
            401 => {
                tracing::error!("the sandbox refused the token (BRAGNAN_SANDBOX_TOKEN differs)");
                Err(Self::unavailable())
            }
            _ => Err(Error::new(ErrorKind::Unavailable, message())),
        }
    }

    pub async fn health(&self) -> Result<Health, Error> {
        let url = self.endpoint("healthz")?;
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, Duration::from_secs(5))
            .await
            .map_err(|_| Self::unavailable())?;
        let res = client.get(url).send().await.map_err(|_| Self::unavailable())?;
        res.json().await.map_err(|_| Self::unavailable())
    }
}
