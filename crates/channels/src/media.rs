//! Files people send in a chat: voice notes, pictures, documents (ADR-0184).
//!
//! A message only says where its files are; the worker fetches them afterwards, through
//! [`crate::ChatChannel::fetch`], never more than [`MAX_BYTES`] each. The address of a file often opens
//! it by itself, so it is never logged nor shown.

use std::time::Duration;

use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::{DownloadError, Policy, reqwest};
use serde::{Deserialize, Serialize};

use crate::{Kind, unavailable};

/// The largest file taken from a chat: what Telegram gives a bot, and what is transcribed at most.
pub const MAX_BYTES: usize = 20 * 1024 * 1024;

/// How long a whole file may take.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(120);

/// A file of a message.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Attached {
    /// What the chat app needs to give its content: an id or an address, as the app has it.
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Recorded in the app: it is listened to like a message, not kept like a file.
    #[serde(default)]
    pub voice: bool,
}

impl std::fmt::Debug for Attached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Attached")
            .field("name", &self.name)
            .field("mime", &self.mime)
            .field("size", &self.size)
            .field("voice", &self.voice)
            .finish_non_exhaustive()
    }
}

impl Attached {
    /// A file by its id; `None` when the app gave none, or something no id or address looks like.
    pub(crate) fn new(id: Option<&str>) -> Option<Self> {
        let id = id.filter(|i| !i.is_empty() && i.len() <= 4000 && !i.chars().any(char::is_control))?;
        Some(Self {
            id: id.to_owned(),
            ..Self::default()
        })
    }

    pub(crate) fn named(mut self, name: Option<&str>) -> Self {
        self.name = name
            .map(|n| n.trim().chars().take(200).collect::<String>())
            .filter(|n| !n.is_empty());
        self
    }

    /// The type without its parameters (`audio/ogg; codecs=opus`).
    pub(crate) fn typed(mut self, mime: Option<&str>) -> Self {
        self.mime = mime
            .and_then(|m| m.split(';').next())
            .map(|m| m.trim().to_ascii_lowercase())
            .filter(|m| m.contains('/') && m.len() <= 100);
        self
    }

    pub(crate) fn sized(mut self, size: Option<u64>) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn spoken(mut self, voice: bool) -> Self {
        self.voice = voice;
        self
    }
}

impl Kind {
    /// What a message is: its words, its files with the words beside them, or neither.
    pub(crate) fn said(name: &str, text: &str, files: Vec<Attached>) -> Self {
        let name: String = name.chars().take(120).collect();
        match (files.is_empty(), text.trim().is_empty()) {
            (false, _) => Kind::Files {
                name,
                text: text.trim().to_owned(),
                files,
            },
            (true, false) => Kind::Text {
                name,
                text: text.to_owned(),
            },
            (true, true) => Kind::Other,
        }
    }
}

pub(crate) fn too_large() -> Error {
    Error::new(ErrorKind::PayloadTooLarge, "The file is too large.")
}

/// The bytes of an answer, at most `max`: an announced length may be absent or wrong.
pub(crate) async fn read(mut res: reqwest::Response, app: &str, max: usize) -> Result<Vec<u8>, Error> {
    let status = res.status();
    if !status.is_success() {
        let kind = match status.as_u16() {
            401 => ErrorKind::Unauthenticated,
            403 => ErrorKind::Forbidden,
            404 | 410 => ErrorKind::NotFound,
            429 => ErrorKind::RateLimited,
            _ => ErrorKind::Unavailable,
        };
        return Err(Error::new(
            kind,
            format!("{app} did not give the file ({status})."),
        ));
    }
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_large());
    }
    let mut out = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| unavailable(app))? {
        if out.len() + chunk.len() > max {
            return Err(too_large());
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// The file at an address the app gave, which opens it without any key of ours. `policy` is the one of
/// the app's own API: public addresses only, but for a test server.
pub(crate) async fn at_address(url: &str, policy: Policy, app: &str, max: usize) -> Result<Vec<u8>, Error> {
    bragnan_net::download(url, policy, TIMEOUT, max)
        .await
        .map_err(|e| match e {
            DownloadError::TooLarge => too_large(),
            DownloadError::Status(s) if matches!(s.as_u16(), 403 | 404 | 410) => {
                Error::new(ErrorKind::NotFound, format!("{app} no longer has the file."))
            }
            _ => unavailable(app),
        })
}

/// A client for an address outside the app's own API, given by the app, where our key goes: only to
/// `hosts`, but for a test server.
pub(crate) async fn client_at(
    url: &str,
    hosts: &[&str],
    policy: Policy,
    app: &str,
) -> Result<(reqwest::Client, url::Url), Error> {
    if !belongs(url, hosts) && policy != Policy::AllowPrivate {
        return Err(unavailable(app));
    }
    let at = bragnan_net::validate_url(url).map_err(|_| unavailable(app))?;
    let client = bragnan_net::client_for(&at, policy, TIMEOUT)
        .await
        .map_err(|_| unavailable(app))?;
    Ok((client, at))
}

/// Whether an address is one of `hosts` or under one of them, over HTTPS.
pub(crate) fn belongs(url: &str, hosts: &[&str]) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str().is_some_and(|h| {
            hosts
                .iter()
                .any(|known| h == *known || h.strip_suffix(known).is_some_and(|before| before.ends_with('.')))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_its_words_or_its_files() {
        assert_eq!(Kind::said("Ada", " ", Vec::new()), Kind::Other);
        assert_eq!(
            Kind::said("Ada", "hi", Vec::new()),
            Kind::Text {
                name: "Ada".into(),
                text: "hi".into()
            }
        );
        let file = Attached::new(Some("f1"))
            .map(|f| f.typed(Some("Audio/OGG; codecs=opus")).spoken(true))
            .unwrap_or_default();
        assert_eq!(file.mime.as_deref(), Some("audio/ogg"));
        assert!(matches!(Kind::said("Ada", "", vec![file]), Kind::Files { files, .. } if files.len() == 1));
        assert_eq!(Attached::new(Some("")), None);
        assert_eq!(Attached::new(Some("a\nb")), None);
    }

    #[test]
    fn a_key_only_goes_to_the_app_that_gave_it() {
        let hosts = &["slack.com"];
        assert!(belongs("https://files.slack.com/files-pri/a", hosts));
        assert!(belongs("https://slack.com/a", hosts));
        for bad in [
            "http://files.slack.com/a",
            "https://notslack.com/a",
            "https://slack.com.example.org/a",
            "https://files.slack.com@example.org/a",
            "file:///etc/passwd",
        ] {
            assert!(!belongs(bad, hosts), "{bad}");
        }
    }

    #[test]
    fn an_address_is_never_written_in_a_log() {
        let file = Attached {
            id: "https://cdn.example/secret".into(),
            ..Attached::default()
        };
        assert!(!format!("{file:?}").contains("secret"));
    }
}
