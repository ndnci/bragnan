//! Chat apps (C-002, ADR-0022): the instance's Telegram bot and WhatsApp Business number.
//!
//! A person links their chat with a one-time code made in the app ([`links`]); after that, what
//! they write there reaches their assistant, approvals come with buttons and notifications can be
//! delivered there. This crate talks to the two official APIs and keeps the links; starting runs
//! and answering approvals is done by the agent (`bragnan_agent::chat`).
//!
//! Every request goes through the egress guard. Tokens are only ever put in request paths or
//! headers, never logged.

pub mod format;
pub mod links;
pub mod telegram;
pub mod whatsapp;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bragnan_core::config::{TelegramConfig, WhatsAppConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, db_err, sqlx};
use bragnan_net::{Policy, Url};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// Longest text sent in one chat message (both APIs allow 4,096 characters).
pub const MAX_TEXT: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Telegram,
    Whatsapp,
}

impl Channel {
    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Telegram => "telegram",
            Channel::Whatsapp => "whatsapp",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "telegram" => Some(Channel::Telegram),
            "whatsapp" => Some(Channel::Whatsapp),
            _ => None,
        }
    }
}

/// Something a person did in a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inbound {
    /// A text message.
    Text {
        /// Identifies the update for deduplication.
        update_id: String,
        /// Telegram chat id or WhatsApp number.
        from: String,
        name: String,
        text: String,
    },
    /// A button of an earlier message was pressed (`data` as sent).
    Button {
        update_id: String,
        from: String,
        data: String,
        /// Telegram callback query to answer (stops the spinner).
        callback_id: Option<String>,
        /// The message carrying the button.
        message_ref: Option<String>,
    },
    /// Anything else (a photo, a sticker, a voice note…).
    Other { update_id: String, from: String },
}

impl Inbound {
    pub fn update_id(&self) -> &str {
        match self {
            Inbound::Text { update_id, .. }
            | Inbound::Button { update_id, .. }
            | Inbound::Other { update_id, .. } => update_id,
        }
    }

    pub fn from(&self) -> &str {
        match self {
            Inbound::Text { from, .. } | Inbound::Button { from, .. } | Inbound::Other { from, .. } => from,
        }
    }
}

/// A reply button: a short label and the data it sends back (at most 64 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    pub data: String,
}

/// A message to send: text, with optional buttons on one row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outgoing {
    pub text: String,
    /// Telegram shows as many as there are; WhatsApp three as buttons, up to ten as a list.
    pub buttons: Vec<Button>,
    /// What opens a list of buttons, in the person's language; at most 20 characters.
    pub choose: Option<&'static str>,
    /// A first line in bold: the subject the message belongs to (ADR-0068), when it is not
    /// already shown by a Telegram topic.
    pub heading: Option<String>,
    /// The Telegram forum topic to post in (private chats with topics on, Bot API 9.3+).
    pub thread: Option<i64>,
    /// The text is Markdown, as the assistant writes: each app shows it its own way. Otherwise it
    /// is sent as it is.
    pub markdown: bool,
}

impl Outgoing {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// An answer of the assistant, written in Markdown.
    pub fn markdown(text: impl Into<String>) -> Self {
        Self {
            markdown: true,
            ..Self::text(text)
        }
    }

    /// The words to send and what each part of them is, at most what one message can hold.
    pub(crate) fn rich(&self) -> format::Rich {
        if self.markdown {
            format::rich(&self.text).bounded(MAX_TEXT)
        } else {
            format::Rich {
                text: self.text.clone(),
                spans: Vec::new(),
            }
        }
    }

    /// The same message under a subject's name.
    pub fn headed(mut self, heading: &str) -> Self {
        let h: String = heading
            .replace(['\n', '\r'], " ")
            .trim()
            .chars()
            .take(HEADING_MAX)
            .collect();
        self.heading = (!h.is_empty()).then_some(h);
        self
    }

    /// The same message in a Telegram topic.
    pub fn in_thread(mut self, thread: Option<i64>) -> Self {
        self.thread = thread;
        self
    }
}

/// Longest text under a picture (both APIs allow 1,024 characters).
const CAPTION_MAX: usize = 1000;

/// Longest subject name put at the top of a message (Telegram topic names allow 128).
pub const HEADING_MAX: usize = 128;

/// Cuts text to what one message can hold.
pub fn bounded(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT {
        return text.to_owned();
    }
    let mut t: String = text.chars().take(MAX_TEXT - 1).collect();
    t.push('…');
    t
}

pub(crate) fn unavailable(what: &str) -> Error {
    Error::new(
        ErrorKind::Unavailable,
        format!("{what} did not answer as expected."),
    )
}

/// An HTTP client for one API, through the egress guard. Addresses are checked when the client is
/// made and it is made again every ten minutes, so DNS changes are followed and checked too.
pub(crate) struct Api {
    base: Url,
    policy: Policy,
    timeout: Duration,
    client: Mutex<Option<(Instant, bragnan_net::reqwest::Client)>>,
}

impl Api {
    pub(crate) fn new(base: &str, timeout: Duration) -> Result<Self, Error> {
        let base = bragnan_net::validate_url(base).map_err(|_| Error::field("api_url", "invalid"))?;
        // Configuration allows plain HTTP for loopback test servers only, outside production.
        let policy = if base.scheme() == "http" {
            Policy::AllowPrivate
        } else {
            Policy::PublicOnly
        };
        Ok(Self {
            base,
            policy,
            timeout,
            client: Mutex::new(None),
        })
    }

    pub(crate) async fn client(&self) -> Result<bragnan_net::reqwest::Client, Error> {
        let mut slot = self.client.lock().await;
        if let Some((made, c)) = slot.as_ref()
            && made.elapsed() < Duration::from_secs(600)
        {
            return Ok(c.clone());
        }
        let c = bragnan_net::client_for(&self.base, self.policy, self.timeout)
            .await
            .map_err(|_| unavailable("The chat service"))?;
        *slot = Some((Instant::now(), c.clone()));
        Ok(c)
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base.as_str().trim_end_matches('/'))
    }
}

/// The chat apps this instance has.
#[derive(Clone, Default)]
pub struct Clients {
    pub telegram: Option<Arc<telegram::Telegram>>,
    pub whatsapp: Option<Arc<whatsapp::WhatsApp>>,
}

impl Clients {
    pub fn from_config(
        telegram: Option<&TelegramConfig>,
        whatsapp: Option<&WhatsAppConfig>,
    ) -> Result<Self, Error> {
        Ok(Self {
            telegram: telegram.map(telegram::Telegram::new).transpose()?.map(Arc::new),
            whatsapp: whatsapp.map(whatsapp::WhatsApp::new).transpose()?.map(Arc::new),
        })
    }

    pub fn any(&self) -> bool {
        self.telegram.is_some() || self.whatsapp.is_some()
    }

    pub fn has(&self, channel: Channel) -> bool {
        match channel {
            Channel::Telegram => self.telegram.is_some(),
            Channel::Whatsapp => self.whatsapp.is_some(),
        }
    }

    /// Sends to a linked chat; returns a reference to the message sent (to edit it later).
    ///
    /// WhatsApp only takes free-form messages within 24 hours of the person's last message;
    /// outside it `send` fails with `Conflict` (see [`whatsapp::WhatsApp::send_template`]).
    pub async fn send(&self, link: &links::Link, out: &Outgoing) -> Result<Option<String>, Error> {
        match link.channel {
            Channel::Telegram => {
                let t = self.telegram.as_ref().ok_or_else(|| unavailable("Telegram"))?;
                t.send(&link.external_id, out).await.map(Some)
            }
            Channel::Whatsapp => {
                let w = self.whatsapp.as_ref().ok_or_else(|| unavailable("WhatsApp"))?;
                if !link.in_window() {
                    return Err(Error::new(
                        ErrorKind::Conflict,
                        "WhatsApp only allows a reply within 24 hours of the person's last message.",
                    ));
                }
                w.send(&link.external_id, out).await.map(Some)
            }
        }
    }

    /// Sends a picture (PNG) with a few words under it.
    pub async fn send_picture(&self, link: &links::Link, png: Vec<u8>, caption: &str) -> Result<(), Error> {
        let caption: String = caption.chars().take(CAPTION_MAX).collect();
        match link.channel {
            Channel::Telegram => {
                let t = self.telegram.as_ref().ok_or_else(|| unavailable("Telegram"))?;
                t.send_picture(&link.external_id, png, caption).await
            }
            Channel::Whatsapp => {
                let w = self.whatsapp.as_ref().ok_or_else(|| unavailable("WhatsApp"))?;
                if !link.in_window() {
                    return Err(Error::new(
                        ErrorKind::Conflict,
                        "WhatsApp only allows a reply within 24 hours of the person's last message.",
                    ));
                }
                w.send_picture(&link.external_id, png, caption).await
            }
        }
    }

    /// Takes the buttons away from a message once answered, saying what was decided.
    pub async fn settle(&self, link: &links::Link, message_ref: &str, text: &str) {
        if let (Channel::Telegram, Some(t)) = (link.channel, &self.telegram)
            && let Err(e) = t.settle(&link.external_id, message_ref, text).await
        {
            tracing::debug!(error = %e, "could not update the chat message");
        }
    }
}

/// Records an update; `false` when it was already handled (a retried webhook, a repeated poll).
pub async fn first_time(db: &Db, channel: Channel, update_id: &str) -> Result<bool, Error> {
    let inserted =
        sqlx::query("INSERT INTO chat_updates (channel, update_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(channel.as_str())
            .bind(update_id.chars().take(200).collect::<String>())
            .execute(db.system())
            .await
            .map_err(db_err)?
            .rows_affected();
    Ok(inserted == 1)
}

/// Forgets handled updates after a week (Telegram and Meta stop retrying long before), and link
/// codes a day after they expired.
pub async fn prune_updates(db: &Db) -> Result<u64, Error> {
    let updates = sqlx::query("DELETE FROM chat_updates WHERE received_at < now() - interval '7 days'")
        .execute(db.system())
        .await
        .map_err(db_err)?
        .rows_affected();
    let codes = sqlx::query("DELETE FROM chat_link_codes WHERE expires_at < now() - interval '1 day'")
        .execute(db.system())
        .await
        .map_err(db_err)?
        .rows_affected();
    Ok(updates + codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut() {
        let long = "a".repeat(MAX_TEXT + 10);
        let b = bounded(&long);
        assert_eq!(b.chars().count(), MAX_TEXT);
        assert!(b.ends_with('…'));
        assert_eq!(bounded("hi"), "hi");
    }

    #[test]
    fn channels_round_trip() {
        for c in [Channel::Telegram, Channel::Whatsapp] {
            assert_eq!(Channel::parse(c.as_str()), Some(c));
        }
        assert_eq!(Channel::parse("sms"), None);
    }
}
