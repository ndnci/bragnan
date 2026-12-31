//! The chat apps Bragnan knows (ADR-0101): what each one is, in [`About`], and what a configured
//! one does, through [`ChatChannel`]. Everything else (links, the agent, notifications, the API and
//! the worker) only goes through these two, so a new chat app is one module and one line of
//! [`ALL`].

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use bragnan_core::config::Config;
use bragnan_core::error::{Error, ErrorKind};
use serde::{Serialize, Serializer};

use crate::{Attached, Inbound, Outgoing};

/// A future a chat app returns; boxed, so that clients of every app fit in one list.
pub type Fut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Makes the client of a chat app when the configuration has one.
pub type Build = fn(&Config) -> Result<Option<Arc<dyn ChatChannel>>, Error>;

/// What a chat app is, the same on every instance.
pub struct About {
    /// Its name in the database, the API and addresses (`telegram`).
    pub id: &'static str,
    /// Its own name, never translated (`Telegram`).
    pub title: &'static str,
    /// People talk to their assistant there; otherwise it only receives notifications, at a
    /// destination each person gives ([`ChatChannel::destination`]) instead of a link code.
    pub two_way: bool,
    /// Tried against the real service. When not, the app says it is not confirmed yet.
    pub confirmed: bool,
    /// The setting of the instance that configures it (`bragnan_settings::catalog`).
    pub setting: &'static str,
    /// The field of that setting a refusal of the service is about.
    pub secret_field: &'static str,
    /// What a person sends to link their chat; `{code}` is the link code. Empty when one-way.
    pub link: &'static str,
    /// What a person sends to unlink it. Empty when one-way.
    pub stop: &'static str,
    /// The sign written before a command (`/tasks`). Empty where the app keeps the slash for its own
    /// commands, or shows none: the name alone is then enough.
    pub slash: &'static str,
    /// Voice notes, pictures and documents sent there reach the assistant ([`ChatChannel::fetch`]).
    pub files: bool,
    /// The assistant can be added to a group and answer there ([`crate::places`]).
    pub groups: bool,
    /// How the app calls what has a conversation of its own inside a chat, in English (`topic`, `thread`); empty when
    /// it has none, or none that Bragnan reads.
    pub topics: &'static str,
    /// The service only lets a business answer within so many hours of the person's last message.
    pub window_hours: Option<i64>,
    /// Several notifications of a subject go as one message (each message counts there).
    pub batches: bool,
    /// Messages can carry buttons. Otherwise their answers are numbered in the text and the person
    /// replies with a number ([`crate::ask`]).
    pub buttons: bool,
    /// The administrator gives the service this instance's webhook address
    /// ([`crate::webhook_path`]); Administration shows it.
    pub callback: bool,
    /// The client of this app when the configuration has one.
    pub build: Build,
}

/// One of the chat apps of [`ALL`].
#[derive(Clone, Copy)]
pub struct Channel(&'static About);

impl Channel {
    pub const TELEGRAM: Channel = Channel(&crate::telegram::ABOUT);
    pub const WHATSAPP: Channel = Channel(&crate::whatsapp::ABOUT);
    pub const DISCORD: Channel = Channel(&crate::discord::ABOUT);
    pub const SLACK: Channel = Channel(&crate::slack::ABOUT);
    pub const MATTERMOST: Channel = Channel(&crate::mattermost::ABOUT);
    pub const ROCKET_CHAT: Channel = Channel(&crate::rocket_chat::ABOUT);
    pub const ZULIP: Channel = Channel(&crate::zulip::ABOUT);
    pub const MATRIX: Channel = Channel(&crate::matrix::ABOUT);
    pub const TEAMS: Channel = Channel(&crate::teams::ABOUT);
    pub const GOOGLE_CHAT: Channel = Channel(&crate::google_chat::ABOUT);
    pub const MESSENGER: Channel = Channel(&crate::messenger::ABOUT);
    pub const LINE: Channel = Channel(&crate::line::ABOUT);
    pub const VIBER: Channel = Channel(&crate::viber::ABOUT);
    pub const SMS: Channel = Channel(&crate::sms::ABOUT);
    pub const SIGNAL: Channel = Channel(&crate::signal::ABOUT);
    pub const IRC: Channel = Channel(&crate::irc::ABOUT);
    pub const XMPP: Channel = Channel(&crate::xmpp::ABOUT);
    pub const NEXTCLOUD_TALK: Channel = Channel(&crate::nextcloud_talk::ABOUT);
    pub const ZALO: Channel = Channel(&crate::zalo::ABOUT);
    pub const FEISHU: Channel = Channel(&crate::feishu::ABOUT);
    pub const WECOM: Channel = Channel(&crate::wecom::ABOUT);
    pub const DINGTALK: Channel = Channel(&crate::dingtalk::ABOUT);
    pub const NTFY: Channel = Channel(&crate::ntfy::ABOUT);
    pub const GOTIFY: Channel = Channel(&crate::gotify::ABOUT);
    pub const PUSHOVER: Channel = Channel(&crate::pushover::ABOUT);
    pub const WEBHOOK: Channel = Channel(&crate::webhook::ABOUT);

    pub fn as_str(self) -> &'static str {
        self.0.id
    }

    pub fn about(self) -> &'static About {
        self.0
    }

    pub fn title(self) -> &'static str {
        self.0.title
    }

    /// A chat app Bragnan knows, by its name.
    pub fn parse(s: &str) -> Option<Self> {
        ALL.iter().copied().find(|c| c.as_str() == s)
    }

    /// The chat app a setting of the instance configures.
    pub fn of_setting(unit: &str) -> Option<Self> {
        ALL.iter().copied().find(|c| c.0.setting == unit)
    }
}

impl PartialEq for Channel {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Eq for Channel {}

impl std::fmt::Debug for Channel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.id)
    }
}

impl Serialize for Channel {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0.id)
    }
}

/// Every chat app Bragnan knows, in the order they are shown.
pub const ALL: &[Channel] = &[
    Channel::TELEGRAM,
    Channel::WHATSAPP,
    Channel::DISCORD,
    Channel::SLACK,
    Channel::MATTERMOST,
    Channel::ROCKET_CHAT,
    Channel::ZULIP,
    Channel::MATRIX,
    Channel::TEAMS,
    Channel::GOOGLE_CHAT,
    Channel::MESSENGER,
    Channel::LINE,
    Channel::VIBER,
    Channel::SMS,
    Channel::SIGNAL,
    Channel::IRC,
    Channel::XMPP,
    Channel::NEXTCLOUD_TALK,
    Channel::ZALO,
    Channel::FEISHU,
    Channel::WECOM,
    Channel::DINGTALK,
    Channel::NTFY,
    Channel::GOTIFY,
    Channel::PUSHOVER,
    Channel::WEBHOOK,
];

/// A call a chat app made to this instance's webhook, as it arrived.
pub struct Hook<'a> {
    /// `GET`: a subscription check; otherwise a `POST` with something that happened.
    pub get: bool,
    /// Header names in lower case.
    pub headers: &'a [(String, String)],
    pub query: &'a [(String, String)],
    pub body: &'a [u8],
    /// Its address, when the app called another domain of this instance than the main one: some sign it, and the app
    /// was not given the new one yet (ADR-0265).
    pub at: Option<&'a str>,
}

impl Hook<'_> {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn param(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// What to do with a webhook call that passed its check.
#[derive(Debug, PartialEq, Eq)]
pub enum HookReply {
    /// Handle these, then answer `200 OK`.
    Updates(Vec<Inbound>),
    /// Answer this text (a subscription challenge).
    Echo(String),
    /// Answer this JSON (Feishu's check of the address, which wants its challenge back as JSON).
    Json(serde_json::Value),
    /// Handle these, then answer `200 OK` with this body, which the service expects.
    Answer {
        updates: Vec<Inbound>,
        content_type: &'static str,
        body: &'static str,
    },
}

/// Where a one-way app sends a person's notifications, once checked ([`ChatChannel::destination`]).
pub struct Destination {
    /// What [`ChatChannel::send`] receives as `to`. Sealed in the database, never shown again.
    pub send_to: String,
    /// What the person sees of it in their list, revealing nothing that lets someone else send
    /// there (`ntfy.sh/…k3`).
    pub label: String,
    /// A secret Bragnan made for it, shown once to the person (the signing secret of a webhook).
    pub secret: Option<String>,
}

impl std::fmt::Debug for Destination {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // What is sent to and the secret never go in a log.
        f.debug_struct("Destination")
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

fn unsupported() -> Error {
    Error::new(ErrorKind::Conflict, "This chat app cannot do that.")
}

/// One line of the menu a chat app shows beside its message box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuCommand {
    /// What is written after the slash.
    pub name: &'static str,
    pub emoji: &'static str,
    /// What it does, in the menu's language.
    pub title: &'static str,
    /// Words may be written after it.
    pub words: bool,
    /// It only makes sense in a group.
    pub in_groups: bool,
}

impl MenuCommand {
    /// The emoji, then what it does, at most `max` characters.
    pub fn line(&self, max: usize) -> String {
        let line = format!("{} {}", self.emoji, self.title);
        line.chars().take(max).collect()
    }
}

/// The commands, by language; the first one is also for every language the app does not find.
pub type Menus = [(&'static str, Vec<MenuCommand>)];

/// A configured chat app. The methods with a default are what not every app has.
pub trait ChatChannel: Send + Sync + 'static {
    fn channel(&self) -> Channel;

    /// Sends a message; returns a reference to it, to change it later (empty when there is none).
    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>>;

    /// Checks a webhook call (its secret or signature) and reads what it carries. A chat app that
    /// does not receive webhooks answers "not found".
    fn webhook(&self, _hook: &Hook<'_>) -> Result<HookReply, Error> {
        Err(Error::not_found())
    }

    /// [`ChatChannel::webhook`] for an app whose check needs the network (the signing keys of
    /// Microsoft or Google). The API calls this one.
    fn receive<'a>(&'a self, hook: &'a Hook<'a>) -> Fut<'a, Result<HookReply, Error>> {
        Box::pin(async move { self.webhook(hook) })
    }

    /// Asks the service whether the configuration works (the token, the number).
    fn check(&self) -> Fut<'_, Result<(), Error>>;

    /// What people write to in the app, when known (`@bragnan_bot`, `+15550001111`).
    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { None })
    }

    /// An address that opens the chat with the link code ready to send.
    fn link_url<'a>(&'a self, _code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// A picture (PNG) with a few words under it.
    fn send_picture<'a>(
        &'a self,
        _to: &'a str,
        _png: Vec<u8>,
        _caption: String,
    ) -> Fut<'a, Result<(), Error>> {
        Box::pin(async { Err(unsupported()) })
    }

    /// [`ChatChannel::send_picture`], in a topic when there is one.
    fn send_picture_in<'a>(
        &'a self,
        to: &'a str,
        _topic: Option<&'a str>,
        png: Vec<u8>,
        caption: String,
    ) -> Fut<'a, Result<(), Error>> {
        self.send_picture(to, png, caption)
    }

    /// Replaces a message once its buttons were answered.
    fn settle<'a>(
        &'a self,
        _to: &'a str,
        _message_ref: &'a str,
        _text: &'a str,
    ) -> Fut<'a, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }

    /// Tells the app a pressed button was seen, with a short notice; `false` when the app has no
    /// such thing (the notice is then sent as a message).
    fn acknowledge<'a>(&'a self, _callback_id: &'a str, _notice: Option<&'a str>) -> Fut<'a, bool> {
        Box::pin(async { false })
    }

    /// Shows that the assistant is writing.
    fn typing<'a>(&'a self, _to: &'a str) -> Fut<'a, ()> {
        Box::pin(async {})
    }

    /// [`ChatChannel::typing`], in a topic when there is one.
    fn typing_in<'a>(&'a self, to: &'a str, _topic: Option<&'a str>) -> Fut<'a, ()> {
        self.typing(to)
    }

    /// What the app can say of a group the assistant is in.
    fn group<'a>(&'a self, _id: &'a str) -> Fut<'a, crate::GroupFacts> {
        Box::pin(async { crate::GroupFacts::default() })
    }

    /// Sends outside the window of [`About::window_hours`] (an approved template).
    fn can_send_late(&self) -> bool {
        false
    }

    fn send_late<'a>(&'a self, _to: &'a str, _text: &'a str) -> Fut<'a, Result<String, Error>> {
        Box::pin(async { Err(unsupported()) })
    }

    /// Whether a subject can have its own thread in the person's chat.
    fn topics(&self) -> Fut<'_, bool> {
        Box::pin(async { false })
    }

    /// A new thread for a subject; returns its id.
    fn create_topic<'a>(&'a self, _to: &'a str, _name: &'a str) -> Fut<'a, Result<String, Error>> {
        Box::pin(async { Err(unsupported()) })
    }

    /// Updates are fetched by the worker ([`ChatChannel::poll`]) rather than received by webhook.
    fn polls(&self) -> bool {
        false
    }

    /// Waits a little for updates after `cursor`; returns them with the next cursor.
    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move { Ok((Vec::new(), cursor.to_owned())) })
    }

    /// The app sends through the one connection the worker reading its chats holds (an IRC server
    /// lets the bot's nickname in once): the other processes leave what they send in the outbox
    /// ([`crate::outbox`]), which that worker empties.
    fn held(&self) -> bool {
        false
    }

    /// Whether this process holds that connection now.
    fn holding(&self) -> bool {
        true
    }

    /// The content of a file a person sent, at most `max` bytes. `from` is the chat it came from.
    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        _file: &'a Attached,
        _max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async { Err(unsupported()) })
    }

    /// Gives the app the commands of its menu, when it has one that a bot fills.
    fn set_menu<'a>(&'a self, _menus: &'a Menus) -> Fut<'a, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }

    /// Points the service at this instance's webhook, or away from it with `None` before polling.
    fn set_webhook<'a>(&'a self, _url: Option<&'a str>) -> Fut<'a, Result<(), Error>> {
        Box::pin(async { Ok(()) })
    }

    /// A one-way app ([`About::two_way`] false): checks what a person gave as their destination (a
    /// topic, a key, an address), asking the service when it can tell, and returns what to keep.
    /// A refusal is a field error on `destination`.
    fn destination<'a>(&'a self, _given: &'a str) -> Fut<'a, Result<Destination, Error>> {
        Box::pin(async { Err(unsupported()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chat_app_has_its_own_name_and_setting() {
        let mut ids: Vec<&str> = ALL.iter().map(|c| c.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), ALL.len());
        for c in ALL {
            let a = c.about();
            assert!(
                a.id.len() <= 30 && a.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{}",
                a.id
            );
            if a.two_way {
                assert!(a.link.contains("{code}"), "{}", a.id);
                assert!(a.stop == format!("{}unlink", a.slash), "{}", a.id);
            } else {
                // Nothing is written there: a person gives a destination instead of a code.
                assert!(
                    a.link.is_empty() && a.stop.is_empty() && !a.callback && !a.buttons && !a.files,
                    "{}",
                    a.id
                );
            }
            assert!(!a.title.is_empty() && !a.secret_field.is_empty());
            assert_eq!(Channel::parse(a.id), Some(*c));
            assert_eq!(Channel::of_setting(a.setting), Some(*c));
        }
        assert_eq!(Channel::parse("fax"), None);
    }
}
