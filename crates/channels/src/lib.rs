//! Chat apps (C-002, ADR-0022, ADR-0101): the instance's bots and business numbers.
//!
//! A person links their chat with a one-time code made in the app ([`links`]); after that, what
//! they write there reaches their assistant, approvals come with buttons and notifications can be
//! delivered there. Each chat app is a module that implements [`ChatChannel`] and has a line in
//! [`channel::ALL`]; this crate keeps the links; starting runs and answering approvals is done by
//! the agent (`bragnan_agent::chat`).
//!
//! Every request goes through the egress guard. Tokens are only ever put in request paths or
//! headers, never logged.

pub mod channel;
pub mod choices;
pub mod dingtalk;
pub mod discord;
pub mod feishu;
pub mod format;
pub mod google_chat;
pub mod gotify;
pub mod irc;
mod jwt;
pub mod line;
pub mod links;
pub mod matrix;
pub mod mattermost;
pub mod media;
pub mod messenger;
mod meta;
pub mod nextcloud_talk;
pub mod ntfy;
pub mod outbox;
pub mod places;
pub mod pushover;
pub mod rocket_chat;
pub mod signal;
pub mod slack;
pub mod sms;
mod socket;
pub mod teams;
pub mod telegram;
#[cfg(feature = "testing")]
pub mod testing;
pub mod viber;
pub mod webhook;
pub mod wecom;
pub mod whatsapp;
pub mod xmpp;
pub mod zalo;
pub mod zulip;

use std::sync::Arc;
use std::time::{Duration, Instant};

use bragnan_core::config::Config;
use bragnan_core::error::{Error, ErrorKind};
use bragnan_db::{Db, db_err, sqlx};
use bragnan_net::{Policy, Url};
use tokio::sync::Mutex;

pub use channel::{ALL, About, Channel, ChatChannel, Destination, Hook, HookReply, MenuCommand, Menus};
pub use choices::ask;
pub use media::Attached;
pub use places::{At, GroupFacts};

/// Longest text sent in one chat message (both APIs allow 4,096 characters).
pub const MAX_TEXT: usize = 4000;

/// Something a person did in a chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inbound {
    /// Identifies the update for deduplication.
    pub update_id: String,
    /// Where to answer: a chat id, a number… In a group, the id of the group.
    pub from: String,
    /// Who wrote it, in which group and which topic.
    pub at: At,
    /// The language the chat app says the person uses (`pt-br`), when it says one.
    pub lang: Option<String>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A text message.
    Text { name: String, text: String },
    /// Voice notes, pictures or documents, and the words beside them.
    Files {
        name: String,
        text: String,
        files: Vec<Attached>,
    },
    /// A button of an earlier message was pressed (`data` as sent).
    Button {
        data: String,
        /// What to acknowledge (a Telegram callback query, which stops the spinner).
        callback_id: Option<String>,
        /// The message carrying the button.
        message_ref: Option<String>,
    },
    /// Anything else (a sticker, a place, a photo where the app does not give it…).
    Other,
    /// An encrypted message the assistant cannot read (Matrix).
    Encrypted,
    /// The topic it was written in was made, or has a new name.
    Topic { name: String },
    /// The topic it was written in had this id until now (Zulip names topics by their title).
    Renamed { from: String },
    /// The group has another id from now on (a Telegram group that became a supergroup).
    Moved { to: String },
}

impl Inbound {
    /// The language of [`bragnan_core::locale::LOCALES`] to answer in, English when unknown.
    pub fn locale(&self) -> &'static str {
        let primary = self
            .lang
            .as_deref()
            .and_then(|l| l.split(['-', '_']).next())
            .unwrap_or("en")
            .to_ascii_lowercase();
        bragnan_core::locale::supported(&primary)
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
    /// already shown by its thread.
    pub heading: Option<String>,
    /// The subject's own thread to post in ([`ChatChannel::topics`]).
    pub thread: Option<String>,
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

    /// [`Outgoing::rich`] under the subject's name in bold, when it is not shown by a thread.
    pub(crate) fn rich_headed(&self) -> format::Rich {
        let mut rich = self.rich();
        if let (Some(h), None) = (&self.heading, &self.thread) {
            let before = h.len() + 1;
            for s in &mut rich.spans {
                s.start += before;
                s.end += before;
            }
            rich.text = format!("{h}\n{}", rich.text);
            let heading = format::Span {
                style: format::Style::Bold,
                start: 0,
                end: h.len(),
            };
            rich.spans.insert(0, heading);
        }
        rich.bounded(MAX_TEXT)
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

    /// The same message in a subject's thread.
    pub fn in_thread(mut self, thread: Option<String>) -> Self {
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

/// At most `max` characters, the end said by "…" when cut.
pub(crate) fn clip_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut t: String = text.chars().take(max.saturating_sub(1)).collect();
    t.push('…');
    t
}

/// At most `max` bytes of UTF-8, the end said by "…" when cut (services that count bytes).
pub(crate) fn clip_bytes(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut cut = max.saturating_sub('…'.len_utf8());
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}…", &text[..cut])
}

/// `a=1&b=2`, for a query or a form (reqwest's own need features this workspace leaves off).
pub(crate) fn encode(pairs: &[(&str, &str)]) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

/// A form as the body of a request.
pub(crate) trait FormBody {
    fn form_body(self, pairs: &[(&str, &str)]) -> Self;
}

impl FormBody for bragnan_net::reqwest::RequestBuilder {
    fn form_body(self, pairs: &[(&str, &str)]) -> Self {
        self.header("content-type", "application/x-www-form-urlencoded")
            .body(encode(pairs))
    }
}

/// Where a chat app calls this instance, after `BRAGNAN_PUBLIC_URL`.
pub fn webhook_path(channel: &str) -> String {
    format!("/api/v1/channels/{channel}/webhook")
}

/// This instance's webhook address for a chat app.
pub fn webhook_url(public_url: &str, channel: &str) -> String {
    format!("{}{}", public_url.trim_end_matches('/'), webhook_path(channel))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// One segment of a path, percent-encoded.
pub(crate) fn segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// A button label in at most `most` characters, cut with an ellipsis.
pub(crate) fn short_label(label: &str, most: usize) -> String {
    if label.chars().count() <= most {
        return label.to_owned();
    }
    label.chars().take(most.saturating_sub(1)).chain(['…']).collect()
}

/// The text, with the labels too long for their buttons written in full under it.
pub(crate) fn with_long_labels(text: &str, buttons: &[Button], most: usize) -> String {
    let mut body = text.to_owned();
    for b in buttons.iter().filter(|b| b.label.chars().count() > most) {
        body.push_str("\n- ");
        body.push_str(&b.label);
    }
    body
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

    /// A server the administrator runs (a Mattermost, a Matrix homeserver…): it may be on their
    /// own network. Cloud metadata addresses stay refused.
    pub(crate) fn private(base: &str, timeout: Duration) -> Result<Self, Error> {
        Ok(Self {
            policy: Policy::AllowPrivate,
            ..Self::new(base, timeout)?
        })
    }

    pub(crate) fn policy(&self) -> Policy {
        self.policy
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

/// The chat apps this instance has configured.
#[derive(Clone, Default)]
pub struct Clients {
    live: Vec<Arc<dyn ChatChannel>>,
    /// Where messages for a connection another worker holds wait ([`outbox`]).
    db: Option<Db>,
    /// The address of this Bragnan, for the links to its screens.
    site: String,
    /// Groups may be tied to a shared space ([`places::SPACES`]).
    spaces: bool,
}

/// Talking to the assistant from a chat app, in `contracts/features.json`.
pub const FEATURE: &str = "chats";

fn closed_window(channel: Channel) -> Error {
    Error::new(
        ErrorKind::Conflict,
        format!(
            "{} only allows a reply within {} hours of the person's last message.",
            channel.title(),
            channel.about().window_hours.unwrap_or_default()
        ),
    )
}

impl Clients {
    /// The chat apps the configuration sets up.
    pub fn from_config(cfg: &Config) -> Result<Self, Error> {
        let mut live = Vec::new();
        // Off, nobody is answered there and nothing is told there.
        let offered = cfg.features.has(FEATURE);
        for c in ALL.iter().filter(|_| offered) {
            if let Some(client) = (c.about().build)(cfg)? {
                live.push(client);
            }
        }
        Ok(Self {
            live,
            db: None,
            site: cfg.public_url.clone(),
            spaces: cfg.features.has(places::SPACES),
        })
    }

    /// These clients (tests, or a configuration made in code).
    pub fn new(live: Vec<Arc<dyn ChatChannel>>) -> Self {
        Self {
            live,
            ..Self::default()
        }
    }

    /// The same clients, able to leave a message for the worker that holds an app's connection.
    #[must_use]
    pub fn with_db(mut self, db: Db) -> Self {
        self.db = Some(db);
        self
    }

    /// The same clients, on an instance where groups may be tied to a shared space, or not.
    #[must_use]
    pub fn with_spaces(mut self, on: bool) -> Self {
        self.spaces = on;
        self
    }

    /// Whether the members of a shared space are answered in the groups tied to it.
    pub fn spaces(&self) -> bool {
        self.spaces
    }

    /// The address of this Bragnan; empty for clients made in code.
    pub fn site(&self) -> &str {
        &self.site
    }

    pub fn any(&self) -> bool {
        !self.live.is_empty()
    }

    pub fn has(&self, channel: Channel) -> bool {
        self.get(channel).is_some()
    }

    pub fn get(&self, channel: Channel) -> Option<&Arc<dyn ChatChannel>> {
        self.live.iter().find(|c| c.channel() == channel)
    }

    pub fn all(&self) -> impl Iterator<Item = &Arc<dyn ChatChannel>> {
        self.live.iter()
    }

    fn of(&self, channel: Channel) -> Result<&Arc<dyn ChatChannel>, Error> {
        self.get(channel).ok_or_else(|| unavailable(channel.title()))
    }

    /// Sends to a linked chat; returns a reference to the message sent (to change it later).
    ///
    /// Outside the window of [`About::window_hours`] it fails with `Conflict`.
    pub async fn send(&self, link: &links::Link, out: &Outgoing) -> Result<String, Error> {
        let c = self.of(link.channel)?;
        if !link.in_window() {
            return Err(closed_window(link.channel));
        }
        let sent = self
            .deliver(c.as_ref(), &link.external_id, &link.placed(out))
            .await;
        match sent {
            // The topic was deleted in the app: said in the chat itself rather than nowhere.
            Err(e) if e.kind == ErrorKind::BadRequest && link.topic().is_some() && out.thread.is_none() => {
                self.deliver(c.as_ref(), &link.external_id, out).await
            }
            sent => sent,
        }
    }

    /// Answers a chat that just wrote (linked or not): its window is open.
    pub async fn reply(&self, channel: Channel, to: &str, out: &Outgoing) -> Result<String, Error> {
        self.deliver(self.of(channel)?.as_ref(), to, out).await
    }

    /// Sends, or leaves the message for the worker that holds the app's connection (no reference
    /// then: such apps change no message once sent).
    async fn deliver(&self, c: &dyn ChatChannel, to: &str, out: &Outgoing) -> Result<String, Error> {
        if c.held() && !c.holding() {
            let db = self.db.as_ref().ok_or_else(|| unavailable(c.channel().title()))?;
            outbox::put(db, c.channel(), to, out).await?;
            return Ok(String::new());
        }
        c.send(to, out).await
    }

    /// Sends a picture (PNG) with a few words under it.
    pub async fn send_picture(&self, link: &links::Link, png: Vec<u8>, caption: &str) -> Result<(), Error> {
        let c = self.of(link.channel)?;
        if !link.in_window() {
            return Err(closed_window(link.channel));
        }
        let caption: String = caption.chars().take(CAPTION_MAX).collect();
        c.send_picture_in(&link.external_id, link.topic(), png, caption)
            .await
    }

    /// Shows that the assistant is writing, where the person wrote.
    pub async fn typing(&self, link: &links::Link) {
        if let Some(c) = self.get(link.channel) {
            c.typing_in(&link.external_id, link.topic()).await;
        }
    }

    /// Takes the buttons away from a message once answered, saying what was decided.
    pub async fn settle(&self, link: &links::Link, message_ref: &str, text: &str) {
        if let Some(c) = self.get(link.channel)
            && let Err(e) = c.settle(&link.external_id, message_ref, text).await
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
    // What a job that never ended left behind.
    let files = sqlx::query("DELETE FROM chat_received WHERE created_at < now() - interval '1 day'")
        .execute(db.system())
        .await
        .map_err(db_err)?
        .rows_affected();
    Ok(updates + codes + files)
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
    fn answers_go_in_the_language_the_chat_app_gives() {
        let with = |lang: Option<&str>| {
            Inbound {
                at: crate::At::default(),
                update_id: "1".into(),
                from: "2".into(),
                lang: lang.map(str::to_owned),
                kind: Kind::Other,
            }
            .locale()
        };
        assert_eq!(with(Some("pt-br")), "pt");
        assert_eq!(with(Some("FR")), "fr");
        assert_eq!(with(Some("tlh")), "en");
        assert_eq!(with(None), "en");
    }
}
