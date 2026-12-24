//! What the core asks the service with. Its address is set by the administrator, on the internal network.

use std::time::Duration;

use bragnan_core::redact::Secret;
use bragnan_net::way_out::{Failure, Kind, WayOut};
use bragnan_net::{Policy, Url};
use uuid::Uuid;

use crate::{Ask, Device, Opened, State, gate};

/// Joining a Tailscale network, then choosing a device.
const WAIT: Duration = Duration::from_secs(75);

#[derive(Debug, Clone)]
pub struct Tunnels {
    url: Url,
    token: Secret<String>,
}

/// A tunnel that is not open, and what there is to choose from when that is why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    pub why: Failure,
    pub devices: Vec<Device>,
}

impl From<Failure> for Closed {
    fn from(why: Failure) -> Self {
        Self {
            why,
            devices: Vec::new(),
        }
    }
}

impl Tunnels {
    /// The service of this instance, when it has one.
    pub fn from_config(cfg: &bragnan_core::config::Config) -> Option<Self> {
        let c = cfg.tunnels.as_ref()?;
        Self::new(&c.url, c.token.clone())
            .inspect_err(|error| tracing::error!(%error, "BRAGNAN_TUNNELS_URL"))
            .ok()
    }

    pub fn new(url: &str, token: Secret<String>) -> Result<Self, bragnan_net::NetError> {
        Ok(Self {
            url: bragnan_net::validate_url(url)?,
            token,
        })
    }

    async fn send(
        &self,
        method: bragnan_net::reqwest::Method,
        id: Uuid,
        ask: Option<&Ask>,
    ) -> Result<bragnan_net::reqwest::Response, Failure> {
        let url = self
            .url
            .join(&format!("v1/tunnels/{id}"))
            .map_err(|_| Failure::Unreachable)?;
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, WAIT)
            .await
            .map_err(|_| Failure::Unreachable)?;
        let mut req = client.request(method, url).bearer_auth(self.token.expose());
        if let Some(ask) = ask {
            req = req.json(ask);
        }
        let res = req.send().await.map_err(|_| Failure::Unreachable)?;
        if res.status().is_success() {
            Ok(res)
        } else {
            Err(Failure::Unreachable)
        }
    }

    /// The proxy that leads into the tunnel `id`, opened if it is not.
    pub async fn open(&self, id: Uuid, ask: &Ask) -> Result<WayOut, Closed> {
        let res = self
            .send(bragnan_net::reqwest::Method::PUT, id, Some(ask))
            .await?;
        let opened: Opened = res.json().await.map_err(|_| Failure::Protocol)?;
        let why = match opened.state {
            State::Up => {
                let host = self.url.host_str().unwrap_or_default();
                let login = Some((gate::USER.to_owned(), opened.password));
                return WayOut::new(Kind::Http, host, opened.port, login, Policy::AllowPrivate)
                    .map_err(|_| Failure::Protocol.into());
            }
            State::Choose => Failure::Device,
            State::DeviceOff => Failure::DeviceOff,
            State::Login => Failure::Login,
            State::Failed | State::Full => Failure::Unreachable,
        };
        Err(Closed {
            why,
            devices: opened.devices,
        })
    }

    /// Closes it, and forgets the identity it had. Nothing is lost when the service does not answer: a tunnel
    /// nobody asks for closes by itself.
    pub async fn forget(&self, id: Uuid) {
        let _ = self.send(bragnan_net::reqwest::Method::DELETE, id, None).await;
    }
}
