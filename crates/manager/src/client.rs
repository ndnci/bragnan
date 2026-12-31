//! What the API uses to talk to the manager.

use std::pin::Pin;
use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url, reqwest};
use futures_util::{Stream, StreamExt as _};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::received::{Lost, Place, Received};
use crate::terminal::{About, Open, Opened, Why};
use crate::{Action, Held, Job, Keep, Order, Status, Use};

/// For what the manager answers at once.
const SOON: Duration = Duration::from_secs(30);
/// Longer than a terminal stays open.
const LONG: Duration = Duration::from_secs(9 * 60 * 60);
/// The largest file over a slow line. The manager stops waiting long before when nothing comes.
const FILE: Duration = Duration::from_secs(2 * 60 * 60);
/// The largest event of a terminal: all that is kept of what it showed, in Base64.
const MOST_SHOWN: usize = 1024 * 1024;

/// An event of what a terminal shows, passed on as it came.
#[derive(Debug, PartialEq, Eq)]
pub struct Shown {
    pub id: Option<String>,
    pub event: String,
    pub data: String,
}

pub struct Watched {
    bytes: Pin<Box<dyn Stream<Item = reqwest::Result<Vec<u8>>> + Send>>,
    read: Vec<u8>,
}

/// The first whole event of `read`, taken out of it. A comment that keeps the connection open is one with nothing.
fn event(read: &mut Vec<u8>) -> Option<Shown> {
    let end = read.windows(2).position(|w| w == b"\n\n")?;
    let whole: Vec<u8> = read.drain(..end + 2).collect();
    let mut shown = Shown {
        id: None,
        event: String::new(),
        data: String::new(),
    };
    for line in String::from_utf8_lossy(&whole).lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.strip_prefix(' ').unwrap_or(value).to_owned();
        match name {
            "id" => shown.id = Some(value),
            "event" => shown.event = value,
            "data" => shown.data = value,
            _ => {}
        }
    }
    Some(shown)
}

impl Watched {
    /// What comes next; `None` when the manager is gone or has said everything.
    pub async fn next(&mut self) -> Option<Shown> {
        loop {
            while let Some(shown) = event(&mut self.read) {
                if !shown.event.is_empty() {
                    return Some(shown);
                }
            }
            if self.read.len() > MOST_SHOWN {
                return None;
            }
            self.read.extend(self.bytes.next().await?.ok()?);
        }
    }
}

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

    /// Asks about a terminal, which belongs to the session `owner`.
    async fn on_terminal(
        &self,
        method: reqwest::Method,
        path: &str,
        owner: &str,
        patience: Duration,
        body: impl FnOnce(reqwest::RequestBuilder) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, Error> {
        let url = self.url.join(path).map_err(|_| Self::unavailable())?;
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, patience)
            .await
            .map_err(|_| Self::unavailable())?;
        let req = client
            .request(method, url)
            .bearer_auth(self.token.expose())
            .header(crate::server::OWNER, owner);
        let res = body(req).send().await.map_err(|_| Self::unavailable())?;
        match res.status().as_u16() {
            200..300 => Ok(res),
            404 => Err(Error::not_found()),
            409 => Err(Error::new(
                ErrorKind::Conflict,
                "What runs in the terminal does not read what is typed.",
            )),
            _ => Err(Self::unavailable()),
        }
    }

    /// Whether a terminal can be opened, and whether the session `owner` needs a code, when one is good for `keep` seconds.
    /// A manager older than this has no answer.
    pub async fn terminals(&self, owner: &str, keep: u64) -> Result<About, Error> {
        let path = format!("/v1/terminal?keep={keep}");
        let res = self
            .on_terminal(reqwest::Method::GET, &path, owner, SOON, |r| r)
            .await?;
        res.json().await.map_err(|_| Self::unavailable())
    }

    /// A terminal, or why there is none: the manager decides.
    pub async fn open_terminal(&self, asked: &Open) -> Result<Result<Opened, Why>, Error> {
        #[derive(Deserialize)]
        struct No {
            why: Why,
        }
        let url = self.url.join("/v1/terminal").map_err(|_| Self::unavailable())?;
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, SOON)
            .await
            .map_err(|_| Self::unavailable())?;
        let sent = client.post(url).bearer_auth(self.token.expose()).json(asked);
        let res = sent.send().await.map_err(|_| Self::unavailable())?;
        if res.status().is_success() {
            return Ok(Ok(res.json().await.map_err(|_| Self::unavailable())?));
        }
        let no: No = res.json().await.map_err(|_| Self::unavailable())?;
        Ok(Err(no.why))
    }

    /// What it shows from `after` on.
    pub async fn watch_terminal(&self, id: Uuid, owner: &str, after: u64) -> Result<Watched, Error> {
        let path = format!("/v1/terminal/{id}?after={after}");
        let res = self
            .on_terminal(reqwest::Method::GET, &path, owner, LONG, |r| r)
            .await?;
        Ok(Watched {
            bytes: Box::pin(res.bytes_stream().map(|b| b.map(|b| b.to_vec()))),
            read: Vec::new(),
        })
    }

    pub async fn type_in_terminal(&self, id: Uuid, owner: &str, text: String) -> Result<(), Error> {
        let path = format!("/v1/terminal/{id}/typed");
        self.on_terminal(reqwest::Method::POST, &path, owner, SOON, |r| r.body(text))
            .await?;
        Ok(())
    }

    /// Sends a file to where the terminal is: `name`, `size` bytes, sent by `who`.
    pub async fn send_to_terminal(
        &self,
        (id, owner, who): (Uuid, &str, &str),
        (name, size, place): (&str, u64, Place),
        body: impl Stream<Item = Result<axum::body::Bytes, axum::Error>> + Send + 'static,
    ) -> Result<Result<Received, Lost>, Error> {
        #[derive(Deserialize)]
        struct No {
            lost: Lost,
        }
        let mut url = self
            .url
            .join(&format!("/v1/terminal/{id}/files"))
            .map_err(|_| Self::unavailable())?;
        url.query_pairs_mut()
            .append_pair("who", who)
            .append_pair("name", name)
            .append_pair("size", &size.to_string())
            .append_pair("place", if place == Place::Apart { "apart" } else { "here" });
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, FILE)
            .await
            .map_err(|_| Self::unavailable())?;
        let sent = client
            .post(url)
            .bearer_auth(self.token.expose())
            .header(crate::server::OWNER, owner)
            .body(reqwest::Body::wrap_stream(body));
        let res = sent.send().await.map_err(|_| Self::unavailable())?;
        match res.status().as_u16() {
            201 => Ok(Ok(res.json().await.map_err(|_| Self::unavailable())?)),
            404 => Err(Error::not_found()),
            _ => {
                let no: No = res.json().await.map_err(|_| Self::unavailable())?;
                Ok(Err(no.lost))
            }
        }
    }

    pub async fn resize_terminal(&self, id: Uuid, owner: &str, cols: u16, rows: u16) -> Result<(), Error> {
        let path = format!("/v1/terminal/{id}/size");
        let size = json!({ "cols": cols, "rows": rows });
        self.on_terminal(reqwest::Method::POST, &path, owner, SOON, |r| r.json(&size))
            .await?;
        Ok(())
    }

    pub async fn close_terminal(&self, id: Uuid, owner: &str) -> Result<(), Error> {
        let path = format!("/v1/terminal/{id}");
        self.on_terminal(reqwest::Method::DELETE, &path, owner, SOON, |r| r)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn events_are_read_whole_however_they_arrive() {
        let mut read = b"id: 5\nevent: text\ndata: aGVsbG8=\n\n:\n\nevent: end\nda".to_vec();
        let first = event(&mut read).unwrap();
        assert_eq!(
            (first.id.as_deref(), first.event.as_str(), first.data.as_str()),
            (Some("5"), "text", "aGVsbG8=")
        );
        assert_eq!(event(&mut read).unwrap().event, "", "only a sign of life");
        assert_eq!(event(&mut read), None);
        read.extend(b"ta: idle\n\n");
        let last = event(&mut read).unwrap();
        assert_eq!(
            (last.id, last.event.as_str(), last.data.as_str()),
            (None, "end", "idle")
        );
        assert!(read.is_empty());
    }
}
