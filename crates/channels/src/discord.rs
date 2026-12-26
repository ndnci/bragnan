// Names of its commands in French. cspell:ignore Choisir modèle
//! Discord (<https://docs.discord.com/developers>): a bot of the Developer Portal. Direct messages
//! only arrive over the Gateway, a WebSocket the worker keeps open (`DIRECT_MESSAGES` intent, which
//! gives their text without the privileged message content intent), with its heartbeat; a lost
//! connection is resumed. Buttons are message components; a press arrives over the Gateway too
//! and is acknowledged at once. Answers are Markdown, mentions never ping anyone.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, DiscordConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::multipart::{Form, Part};
use bragnan_net::reqwest::{RequestBuilder, StatusCode};
use bragnan_net::ws::WebSocket;
use serde_json::{Value, json};
use tokio::sync::{Mutex, OnceCell};
use tokio::time::Instant;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply, Menus};
use crate::socket::{self, Read};
use crate::{Api, Attached, Inbound, Kind, Outgoing, unavailable};

pub static ABOUT: About = About {
    id: "discord",
    title: "Discord",
    two_way: true,
    confirmed: false,
    setting: "discord",
    secret_field: "bot_token",
    link: "link {code}",
    stop: "/unlink",
    slash: "/",
    files: true,
    window_hours: None,
    batches: false,
    buttons: true,
    callback: false,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.discord {
        Some(d) => Some(Arc::new(Discord::new(d)?)),
        None => None,
    })
}

/// A message holds at most 2,000 characters.
const MAX_TEXT: usize = 2000;

/// `DIRECT_MESSAGES`: messages and button presses in direct messages.
const INTENTS: u64 = 1 << 12;

/// Discord resets a token after 1,000 identifications in a day: never more than one a minute.
const IDENTIFY_GAP: Duration = Duration::from_secs(60);

/// Discord asks bots to say who they are this way.
const AGENT: &str = concat!(
    "DiscordBot (https://github.com/ndnci/bragnan, ",
    env!("CARGO_PKG_VERSION"),
    ")"
);

#[derive(Default)]
struct Gateway {
    ws: Option<WebSocket>,
    beat: Duration,
    next_beat: Option<Instant>,
    /// The last heartbeat was answered; otherwise the connection is dead.
    answered: bool,
    seq: Option<i64>,
    /// To resume after a lost connection: the session and where to resume it.
    session: Option<(String, String)>,
    identified: Option<Instant>,
}

pub struct Discord {
    api: Api,
    token: String,
    /// The bot's user id and name.
    me: OnceCell<(String, String)>,
    gateway: Mutex<Gateway>,
}

/// A Discord id (a snowflake): digits only, so that it is safe in a path.
fn snowflake(s: &str) -> Result<&str, Error> {
    if !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()) {
        Ok(s)
    } else {
        Err(Error::field("channel", "invalid"))
    }
}

impl Discord {
    pub fn new(cfg: &DiscordConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            token: cfg.token.expose().clone(),
            me: OnceCell::new(),
            gateway: Mutex::new(Gateway::default()),
        })
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let url = self.api.url(path);
        let request = match method {
            "GET" => client.get(url),
            "PATCH" => client.patch(url),
            "PUT" => client.put(url),
            _ => client.post(url),
        };
        let res = fill(
            request
                .header("authorization", format!("Bot {}", self.token))
                .header("user-agent", AGENT),
        )
        .send()
        .await
        .map_err(|_| unavailable("Discord"))?;
        let status = res.status();
        if status == StatusCode::NO_CONTENT {
            return Ok(Value::Null);
        }
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        let kind = match status {
            StatusCode::UNAUTHORIZED => ErrorKind::Unauthenticated,
            // The person shares no server with the bot, or blocked it.
            StatusCode::FORBIDDEN => ErrorKind::Forbidden,
            StatusCode::TOO_MANY_REQUESTS => ErrorKind::RateLimited,
            StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!("Discord refused the request ({status})."),
        ))
    }

    async fn me(&self) -> Result<&(String, String), Error> {
        self.me
            .get_or_try_init(|| async {
                let me = self.call("GET", "/users/@me", |r| r).await?;
                let id = me["id"].as_str().ok_or_else(|| unavailable("Discord"))?;
                Ok((
                    id.to_owned(),
                    me["username"].as_str().unwrap_or_default().to_owned(),
                ))
            })
            .await
    }

    /// Connects, reads Hello, then resumes the session or identifies.
    async fn open(&self, g: &mut Gateway) -> Result<(), Error> {
        let base = match &g.session {
            Some((_, resume)) => resume.clone(),
            None => {
                let v = self.call("GET", "/gateway/bot", |r| r).await?;
                v["url"]
                    .as_str()
                    .ok_or_else(|| unavailable("Discord"))?
                    .to_owned()
            }
        };
        let url = format!("{}/?v=10&encoding=json", base.trim_end_matches('/'));
        let mut ws = socket::open(&url, self.api.policy(), &[], "Discord").await?;
        let until = Instant::now() + Duration::from_secs(20);
        let hello = loop {
            let Read::Json(v) = socket::read(&mut ws, until, "Discord").await? else {
                return Err(unavailable("Discord"));
            };
            if v["op"].as_i64() == Some(10) {
                break v;
            }
        };
        let beat = hello["d"]["heartbeat_interval"].as_u64().unwrap_or(41_250);
        g.beat = Duration::from_millis(beat.clamp(1_000, 120_000));
        match (&g.session, g.seq) {
            (Some((session, _)), Some(seq)) => {
                let resume =
                    json!({ "op": 6, "d": { "token": self.token, "session_id": session, "seq": seq } });
                socket::send(&mut ws, &resume, "Discord").await?;
            }
            _ => {
                if g.identified.is_some_and(|at| at.elapsed() < IDENTIFY_GAP) {
                    return Err(unavailable("Discord"));
                }
                g.identified = Some(Instant::now());
                g.session = None;
                g.seq = None;
                let identify = json!({ "op": 2, "d": { "token": self.token, "intents": INTENTS,
                    "properties": { "os": std::env::consts::OS, "browser": "bragnan", "device": "bragnan" } } });
                socket::send(&mut ws, &identify, "Discord").await?;
            }
        }
        // The first heartbeat comes after a part of the interval, as Discord asks.
        g.next_beat = Some(Instant::now() + g.beat / 2);
        g.answered = true;
        g.ws = Some(ws);
        Ok(())
    }

    async fn listen(&self) -> Result<Vec<Inbound>, Error> {
        let me = self.me().await?.0.clone();
        let mut g = self.gateway.lock().await;
        if g.ws.is_none() {
            self.open(&mut g).await?;
        }
        let until = Instant::now() + socket::WAIT;
        let mut out = Vec::new();
        loop {
            let beat_at = g.next_beat.unwrap_or(until);
            let Some(ws) = g.ws.as_mut() else {
                return Ok(out);
            };
            let read = match socket::read(ws, until.min(beat_at), "Discord").await {
                Ok(r) => r,
                Err(e) => {
                    g.ws = None;
                    return if out.is_empty() { Err(e) } else { Ok(out) };
                }
            };
            let v = match read {
                Read::Quiet if Instant::now() >= beat_at => {
                    // No answer to the last heartbeat: the connection is dead, it is resumed.
                    if !g.answered {
                        g.ws = None;
                        return Ok(out);
                    }
                    self.heartbeat(&mut g).await?;
                    continue;
                }
                Read::Quiet => return Ok(out),
                Read::Json(v) => v,
            };
            if let Some(s) = v["s"].as_i64() {
                g.seq = Some(s);
            }
            match v["op"].as_i64() {
                Some(0) => {
                    let d = &v["d"];
                    match v["t"].as_str() {
                        Some("READY") => {
                            if let (Some(s), Some(r)) =
                                (d["session_id"].as_str(), d["resume_gateway_url"].as_str())
                            {
                                g.session = Some((s.to_owned(), r.to_owned()));
                            }
                        }
                        Some(t) => {
                            if let Some((inbound, press)) = parse_dispatch(t, d, &me) {
                                if let Some(press) = press {
                                    self.acknowledge_press(&press).await;
                                }
                                out.push(inbound);
                            }
                        }
                        None => {}
                    }
                    if !out.is_empty() {
                        return Ok(out);
                    }
                }
                Some(1) => self.heartbeat(&mut g).await?,
                // Reconnect: resumed by the next poll.
                Some(7) => {
                    g.ws = None;
                    return Ok(out);
                }
                // Invalid session: a new one is needed when it cannot be resumed.
                Some(9) => {
                    if v["d"].as_bool() != Some(true) {
                        g.session = None;
                        g.seq = None;
                    }
                    g.ws = None;
                    return Ok(out);
                }
                Some(11) => g.answered = true,
                _ => {}
            }
        }
    }

    async fn heartbeat(&self, g: &mut Gateway) -> Result<(), Error> {
        let beat = json!({ "op": 1, "d": g.seq });
        let Some(ws) = g.ws.as_mut() else {
            return Ok(());
        };
        if let Err(e) = socket::send(ws, &beat, "Discord").await {
            g.ws = None;
            return Err(e);
        }
        g.answered = false;
        g.next_beat = Some(Instant::now() + g.beat);
        Ok(())
    }

    /// Tells Discord a press was seen (within its three seconds); the message is changed later. A command of
    /// the menu wants a message instead, which only the person sees: the answer follows it.
    async fn acknowledge_press(&self, Press { id, token, command }: &Press) {
        let body = if *command {
            json!({ "type": 4, "data": { "content": "👍", "flags": 64 } })
        } else {
            json!({ "type": 6 })
        };
        let ok = snowflake(id).is_ok()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.');
        if !ok {
            return;
        }
        let path = format!("/interactions/{id}/{token}/callback");
        if let Err(e) = self.call("POST", &path, |r| r.json(&body)).await {
            tracing::debug!(error = %e.message, "Discord press not acknowledged");
        }
    }
}

/// A press to acknowledge: a button, or a command of the menu.
#[derive(Debug, PartialEq, Eq)]
pub struct Press {
    id: String,
    token: String,
    command: bool,
}

/// Discord's names for the languages of Bragnan; it does not have them all.
fn discord_locale(locale: &str) -> Option<&str> {
    match locale {
        "en" => Some("en-US"),
        "es" => Some("es-ES"),
        "pt" => Some("pt-BR"),
        "sv" => Some("sv-SE"),
        "nb" => Some("no"),
        "zh" => Some("zh-CN"),
        "ar" | "az" | "hy" | "ka" => None,
        other => Some(other),
    }
}

/// The commands, each with what it does in every language (at most 100 characters), in direct messages.
fn menu_body(menus: &Menus) -> Value {
    let Some((_, first)) = menus.first() else {
        return json!([]);
    };
    let commands = first.iter().enumerate().map(|(i, c)| {
        let said: serde_json::Map<String, Value> = menus
            .iter()
            .filter_map(|(l, all)| Some((discord_locale(l)?.to_owned(), json!(all.get(i)?.line(100)))))
            .collect();
        let mut body = json!({ "type": 1, "name": c.name, "description": c.line(100),
                               "description_localizations": said, "contexts": [1] });
        if c.words {
            body["options"] = json!([{ "type": 3, "name": "words", "description": "…", "required": false }]);
        }
        body
    });
    Value::Array(commands.collect())
}

fn press_of(d: &Value, command: bool) -> Option<Press> {
    Some(Press {
        id: d["id"].as_str()?.to_owned(),
        token: d["token"].as_str()?.to_owned(),
        command,
    })
}

/// One Gateway event; `None` for what is not a direct message of a person or a press of a button.
pub fn parse_dispatch(t: &str, d: &Value, me: &str) -> Option<(Inbound, Option<Press>)> {
    // Direct messages only: a server's messages have its id.
    if d.get("guild_id").is_some_and(|g| !g.is_null()) {
        return None;
    }
    match t {
        "MESSAGE_CREATE" => {
            let author = &d["author"];
            if author["bot"].as_bool() == Some(true) || author["id"].as_str() == Some(me) {
                return None;
            }
            let text = d["content"].as_str().unwrap_or_default();
            // A voice message is one whose flags have this bit.
            let voice = d["flags"].as_u64().unwrap_or_default() & (1 << 13) != 0;
            let files = d["attachments"].as_array().into_iter().flatten().filter_map(|a| {
                let file = Attached::new(a["url"].as_str())?
                    .named(a["filename"].as_str())
                    .typed(a["content_type"].as_str())
                    .sized(a["size"].as_u64());
                Some(file.spoken(voice))
            });
            let name = author["global_name"]
                .as_str()
                .or(author["username"].as_str())
                .unwrap_or_default();
            let kind = Kind::said(name, text, files.collect());
            let inbound = Inbound {
                update_id: d["id"].as_str()?.to_owned(),
                from: d["channel_id"].as_str()?.to_owned(),
                lang: None,
                kind,
            };
            Some((inbound, None))
        }
        // A message component (type 3): a button.
        "INTERACTION_CREATE" if d["type"].as_i64() == Some(3) => {
            let channel = d["channel_id"].as_str().or(d["channel"]["id"].as_str())?;
            let inbound = Inbound {
                update_id: d["id"].as_str()?.to_owned(),
                from: channel.to_owned(),
                lang: d["locale"].as_str().map(|l| l.chars().take(16).collect()),
                kind: Kind::Button {
                    data: d["data"]["custom_id"].as_str().unwrap_or_default().to_owned(),
                    callback_id: None,
                    message_ref: d["message"]["id"].as_str().map(str::to_owned),
                },
            };
            Some((inbound, Some(press_of(d, false)?)))
        }
        // A command of the menu (type 2), with the words written after it: as if it had been typed.
        "INTERACTION_CREATE" if d["type"].as_i64() == Some(2) => {
            let channel = d["channel_id"].as_str().or(d["channel"]["id"].as_str())?;
            let user = &d["user"];
            let name = user["global_name"].as_str().or(user["username"].as_str());
            let words = d["data"]["options"][0]["value"].as_str().unwrap_or_default();
            let text = format!("/{} {words}", d["data"]["name"].as_str()?);
            let inbound = Inbound {
                update_id: d["id"].as_str()?.to_owned(),
                from: channel.to_owned(),
                lang: d["locale"].as_str().map(|l| l.chars().take(16).collect()),
                kind: Kind::Text {
                    name: name.unwrap_or_default().chars().take(120).collect(),
                    text: text.trim_end().to_owned(),
                },
            };
            Some((inbound, Some(press_of(d, true)?)))
        }
        _ => None,
    }
}

/// The body of a new message: Markdown, no mention pings anyone, no link previews, and buttons in
/// rows of five.
pub fn message_body(out: &Outgoing) -> Value {
    let content = out.rich_headed().fit(MAX_TEXT, crate::format::Rich::markdown);
    let mut body = json!({ "content": content, "allowed_mentions": { "parse": [] }, "flags": 4 });
    if !out.buttons.is_empty() {
        let rows: Vec<Value> = out
            .buttons
            .iter()
            .take(25)
            .enumerate()
            .map(|(i, b)| {
                json!({ "type": 2, "style": if i == 0 { 1 } else { 2 },
                        "label": b.label.chars().take(80).collect::<String>(),
                        "custom_id": b.data.chars().take(100).collect::<String>() })
            })
            .collect::<Vec<_>>()
            .chunks(5)
            .map(|row| json!({ "type": 1, "components": row }))
            .collect();
        body["components"] = json!(rows);
    }
    body
}

impl ChatChannel for Discord {
    fn channel(&self) -> Channel {
        Channel::DISCORD
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let path = format!("/channels/{}/messages", snowflake(to)?);
            let body = message_body(out);
            let v = self.call("POST", &path, |r| r.json(&body)).await?;
            Ok(v["id"].as_str().unwrap_or_default().to_owned())
        })
    }

    fn webhook(&self, _hook: &Hook<'_>) -> Result<HookReply, Error> {
        Err(Error::not_found())
    }

    /// Replaces the whole list of the bot's commands. The id of a bot is the one of its application.
    fn set_menu<'a>(&'a self, menus: &'a Menus) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let path = format!("/applications/{}/commands", snowflake(&self.me().await?.0)?);
            let body = menu_body(menus);
            self.call("PUT", &path, |r| r.json(&body)).await.map(|_| ())
        })
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move {
            let policy = self.api.policy();
            // Its addresses are signed for a day, and only on its own servers.
            if !crate::media::belongs(&file.id, &["discordapp.com", "discordapp.net"])
                && policy != bragnan_net::Policy::AllowPrivate
            {
                return Err(unavailable("Discord"));
            }
            crate::media::at_address(&file.id, policy, "Discord", max).await
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call("GET", "/users/@me", |r| r).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async {
            let name = &self.me().await.ok()?.1;
            (!name.is_empty()).then(|| format!("@{name}"))
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let path = format!("/channels/{}/messages", snowflake(to)?);
            let caption = Outgoing::text(caption)
                .rich()
                .fit(MAX_TEXT, crate::format::Rich::markdown);
            let payload = json!({ "content": caption, "allowed_mentions": { "parse": [] },
                                  "attachments": [{ "id": 0, "filename": "chart.png" }] });
            let file = Part::bytes(png)
                .file_name("chart.png")
                .mime_str("image/png")
                .map_err(Error::internal)?;
            let form = Form::new()
                .text("payload_json", payload.to_string())
                .part("files[0]", file);
            self.call("POST", &path, |r| r.multipart(form)).await.map(|_| ())
        })
    }

    fn settle<'a>(&'a self, to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let path = format!(
                "/channels/{}/messages/{}",
                snowflake(to)?,
                snowflake(message_ref)?
            );
            let content = Outgoing::text(text)
                .rich()
                .fit(MAX_TEXT, crate::format::Rich::markdown);
            let body = json!({ "content": content, "components": [], "allowed_mentions": { "parse": [] } });
            self.call("PATCH", &path, |r| r.json(&body)).await.map(|_| ())
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            if let Ok(to) = snowflake(to) {
                let _ = self.call("POST", &format!("/channels/{to}/typing"), |r| r).await;
            }
        })
    }

    fn polls(&self) -> bool {
        true
    }

    fn poll<'a>(&'a self, cursor: &'a str) -> Fut<'a, Result<(Vec<Inbound>, String), Error>> {
        Box::pin(async move { Ok((self.listen().await?, cursor.to_owned())) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Button;

    #[test]
    fn direct_messages_and_presses_are_read_the_rest_is_not() {
        let dm = json!({ "id": "11", "channel_id": "22", "content": "link ABCD2345",
                         "author": { "id": "33", "username": "ada", "global_name": "Ada" } });
        let (inbound, press) = parse_dispatch("MESSAGE_CREATE", &dm, "99").unwrap_or_else(|| panic!("dm"));
        assert_eq!(
            inbound,
            Inbound {
                update_id: "11".into(),
                from: "22".into(),
                lang: None,
                kind: Kind::Text {
                    name: "Ada".into(),
                    text: "link ABCD2345".into()
                }
            }
        );
        assert_eq!(press, None);
        let mut guild = dm.clone();
        guild["guild_id"] = json!("44");
        assert!(parse_dispatch("MESSAGE_CREATE", &guild, "99").is_none());
        let mut bot = dm.clone();
        bot["author"]["bot"] = json!(true);
        assert!(parse_dispatch("MESSAGE_CREATE", &bot, "99").is_none());
        assert!(parse_dispatch("MESSAGE_CREATE", &dm, "33").is_none(), "its own");

        let pressed = json!({ "id": "55", "type": 3, "token": "tok", "channel_id": "22", "locale": "de",
                              "data": { "custom_id": "a:x:y" }, "message": { "id": "66" }, "user": { "id": "33" } });
        let (inbound, press) =
            parse_dispatch("INTERACTION_CREATE", &pressed, "99").unwrap_or_else(|| panic!("press"));
        assert_eq!(inbound.lang.as_deref(), Some("de"));
        assert_eq!(
            inbound.kind,
            Kind::Button {
                data: "a:x:y".into(),
                callback_id: None,
                message_ref: Some("66".into())
            }
        );
        let seen = |command| {
            Some(Press {
                id: "55".into(),
                token: "tok".into(),
                command,
            })
        };
        assert_eq!(press, seen(false));

        // A command of the menu is read as if it had been typed, with the words after it.
        let mut asked = json!({ "id": "55", "type": 2, "token": "tok", "channel_id": "22", "locale": "fr",
                                "data": { "name": "model", "options": [{ "name": "words", "value": "mini" }] },
                                "user": { "id": "33", "username": "ada" } });
        for (words, written) in [(true, "/model mini"), (false, "/model")] {
            if !words {
                asked["data"]["options"] = Value::Null;
            }
            let (inbound, press) =
                parse_dispatch("INTERACTION_CREATE", &asked, "99").unwrap_or_else(|| panic!("command"));
            assert_eq!(inbound.from, "22");
            assert_eq!(
                inbound.kind,
                Kind::Text {
                    name: "ada".into(),
                    text: written.into()
                }
            );
            assert_eq!(press, seen(true));
        }
    }

    #[test]
    fn the_menu_is_only_in_direct_messages_and_in_the_languages_discord_has() {
        let menu = |title| {
            vec![crate::MenuCommand {
                name: "model",
                emoji: "🧠",
                title,
                words: true,
            }]
        };
        let body = menu_body(&[
            ("fr", menu("Choisir le modèle")),
            ("en", menu("Choose the model")),
            ("ka", menu("x")),
        ]);
        assert_eq!(body.as_array().map(Vec::len), Some(1));
        assert_eq!(body[0]["description"], "🧠 Choisir le modèle");
        assert_eq!(
            body[0]["description_localizations"],
            json!({ "fr": "🧠 Choisir le modèle", "en-US": "🧠 Choose the model" })
        );
        assert_eq!(body[0]["contexts"], json!([1]));
        assert_eq!(body[0]["options"][0]["required"], false);
        assert_eq!(menu_body(&[]), json!([]));
    }

    #[test]
    fn buttons_come_in_rows_of_five_and_nobody_is_pinged() {
        let out = Outgoing {
            buttons: (0..7)
                .map(|i| Button {
                    label: format!("Option {i}"),
                    data: format!("c:r:{i}"),
                })
                .collect(),
            ..Outgoing::text("Pick one, @everyone")
        };
        let body = message_body(&out);
        assert_eq!(body["content"], "Pick one, \\@everyone");
        assert_eq!(body["allowed_mentions"]["parse"], json!([]));
        assert_eq!(body["components"].as_array().map(Vec::len), Some(2));
        assert_eq!(
            body["components"][0]["components"].as_array().map(Vec::len),
            Some(5)
        );
        assert_eq!(body["components"][0]["components"][0]["style"], 1);
        assert_eq!(body["components"][1]["components"][1]["custom_id"], "c:r:6");
    }

    #[test]
    fn only_ids_go_in_paths() {
        assert!(snowflake("123456789012345678").is_ok());
        for bad in ["", "12/../x", "abc", "123456789012345678901"] {
            assert!(snowflake(bad).is_err(), "{bad}");
        }
    }
}
