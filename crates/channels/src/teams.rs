//! A Microsoft Teams bot (ADR-0103,
//! <https://learn.microsoft.com/en-us/microsoftteams/platform/agents-in-teams/connect-agent-without-sdk>).
//! Teams calls the webhook with a token signed by the Bot Framework (its OpenID keys, endorsed for
//! `msteams`), issued for the bot's app id; only one-to-one chats of the organization's own tenant
//! are read. Answers go to the service address the last call gave, which must be Microsoft's.
//! Answers to press are an Adaptive Card whose buttons come back as a message; the card is
//! replaced once one is pressed.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::config::{Config, TeamsConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};
use time::OffsetDateTime;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::jwt::KeySet;
use crate::{Api, FormBody, Inbound, Kind, Outgoing, format, segment, short_label, unavailable};

pub static ABOUT: About = About {
    id: "teams",
    title: "Microsoft Teams",
    two_way: true,
    confirmed: false,
    setting: "teams",
    secret_field: "app_password",
    link: "link {code}",
    stop: "unlink",
    slash: "",
    files: false,
    groups: false,
    topics: "",
    window_hours: None,
    batches: false,
    buttons: true,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.teams {
        Some(c) => Some(Arc::new(Teams::new(c)?)),
        None => None,
    })
}

const ISSUER: &str = "https://api.botframework.com";
const SCOPE: &str = "https://api.botframework.com/.default";
const DEFAULT_OPENID: &str = "https://login.botframework.com/v1/.well-known/openidconfiguration";
/// Microsoft's global address, for a conversation no call has named one for yet.
const GLOBAL_SERVICE: &str = "https://smba.trafficmanager.net/teams/";
/// The hosts of Microsoft's service addresses (public, government and national clouds).
const SERVICE_HOSTS: &[&str] = &[
    "trafficmanager.net",
    "botframework.com",
    "teams.microsoft.com",
    "teams.microsoft.us",
    "botframework.azure.us",
];
/// A message takes about 100 KB; text stays well under it.
const MAX_TEXT: usize = 20_000;
/// A picture inside a message takes at most 1 MB.
const MAX_PICTURE: usize = 1024 * 1024;
const MAX_LABEL: usize = 40;
/// Service addresses kept for so many conversations; the oldest are forgotten after.
const MAX_REMEMBERED: usize = 10_000;

pub struct Teams {
    app_id: String,
    tenant_id: String,
    password: String,
    login: Api,
    keys: KeySet,
    /// The origin of a test server allowed as a service address (never in production).
    test_origin: Option<String>,
    token: Mutex<Option<(Instant, Zeroizing<String>)>>,
    /// The service address the last call of each conversation gave, and the last one of all.
    services: Mutex<(HashMap<String, String>, Option<String>)>,
    /// One client per service address.
    apis: Mutex<HashMap<String, Arc<Api>>>,
}

impl std::fmt::Debug for Teams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Teams").finish_non_exhaustive()
    }
}

fn origin(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    Some(u.origin().ascii_serialization())
}

/// Text of a Teams message, without the HTML it may carry.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

/// The activity to send: text, or a card with the text and its answers to press (Teams cuts a
/// message with both text and a card in two).
pub fn activity(out: &Outgoing) -> Value {
    let text = out.rich_headed().fit(MAX_TEXT, format::Rich::markdown);
    if out.buttons.is_empty() {
        return json!({ "type": "message", "textFormat": "markdown", "text": text });
    }
    let actions: Vec<Value> = out
        .buttons
        .iter()
        .map(|b| json!({ "type": "Action.Submit", "title": short_label(&b.label, MAX_LABEL), "data": { "bragnan": b.data } }))
        .collect();
    json!({ "type": "message", "attachments": [{
        "contentType": "application/vnd.microsoft.card.adaptive",
        "content": { "type": "AdaptiveCard", "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                     "version": "1.4", "body": [{ "type": "TextBlock", "text": text, "wrap": true }],
                     "actions": actions } }] })
}

impl Teams {
    pub fn new(cfg: &TeamsConfig) -> Result<Self, Error> {
        Ok(Self {
            app_id: cfg.app_id.clone(),
            tenant_id: cfg.tenant_id.clone(),
            password: cfg.app_password.expose().clone(),
            login: Api::new(&cfg.login_url, Duration::from_secs(30))?,
            keys: KeySet::openid(&cfg.openid_url),
            test_origin: (cfg.openid_url != DEFAULT_OPENID)
                .then(|| origin(&cfg.openid_url))
                .flatten(),
            token: Mutex::new(None),
            services: Mutex::new((HashMap::new(), None)),
            apis: Mutex::new(HashMap::new()),
        })
    }

    /// Whether answers may be sent to this address: Microsoft's, over HTTPS.
    pub fn service_allowed(&self, url: &str) -> bool {
        let Ok(u) = url::Url::parse(url) else {
            return false;
        };
        if self.test_origin.as_deref() == Some(u.origin().ascii_serialization().as_str()) {
            return true;
        }
        let host = u.host_str().unwrap_or_default().to_ascii_lowercase();
        u.scheme() == "https"
            && u.username().is_empty()
            && SERVICE_HOSTS
                .iter()
                .any(|h| host == *h || host.ends_with(&format!(".{h}")))
    }

    /// Whether the token's claims and key are the Bot Framework's, for this bot and this activity.
    pub fn trusted(&self, claims: &Value, endorsements: &[String], activity: &Value) -> bool {
        let channel = activity["channelId"].as_str().unwrap_or_default();
        claims["iss"].as_str() == Some(ISSUER)
            && claims["aud"].as_str() == Some(self.app_id.as_str())
            && channel == "msteams"
            && endorsements.iter().any(|e| e == channel)
            && claims["serviceUrl"]
                .as_str()
                .is_none_or(|s| Some(s) == activity["serviceUrl"].as_str())
    }

    /// A message of a one-to-one chat of this organization, or a pressed card button.
    pub fn parse(&self, a: &Value) -> Option<Inbound> {
        let tenant = a["channelData"]["tenant"]["id"]
            .as_str()
            .or_else(|| a["conversation"]["tenantId"].as_str())?;
        if a["type"].as_str() != Some("message")
            || !tenant.eq_ignore_ascii_case(&self.tenant_id)
            || a["conversation"]["conversationType"].as_str() != Some("personal")
        {
            return None;
        }
        let id = a["id"].as_str().filter(|i| i.len() <= 200)?;
        let conversation = a["conversation"]["id"].as_str().filter(|c| c.len() <= 500)?;
        let kind = match a["value"]["bragnan"].as_str() {
            Some(data) => Kind::Button {
                data: data.to_owned(),
                callback_id: None,
                message_ref: a["replyToId"].as_str().map(str::to_owned),
            },
            None => match a["text"].as_str().map(plain).filter(|t| !t.is_empty()) {
                Some(text) => Kind::Text {
                    name: a["from"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(120)
                        .collect(),
                    text,
                },
                None => Kind::Other,
            },
        };
        Some(Inbound {
            at: crate::At::default(),
            update_id: id.to_owned(),
            from: conversation.to_owned(),
            lang: a["locale"].as_str().map(str::to_owned),
            kind,
        })
    }

    async fn remember(&self, conversation: &str, service: &str) {
        let mut s = self.services.lock().await;
        if s.0.len() >= MAX_REMEMBERED && !s.0.contains_key(conversation) {
            s.0.clear();
        }
        s.0.insert(conversation.to_owned(), service.to_owned());
        s.1 = Some(service.to_owned());
    }

    async fn service_of(&self, conversation: &str) -> String {
        let s = self.services.lock().await;
        s.0.get(conversation)
            .or(s.1.as_ref())
            .cloned()
            .unwrap_or_else(|| GLOBAL_SERVICE.to_owned())
    }

    async fn api_for(&self, service: &str) -> Result<Arc<Api>, Error> {
        let base = service.trim_end_matches('/').to_owned();
        let mut apis = self.apis.lock().await;
        if let Some(api) = apis.get(&base) {
            return Ok(api.clone());
        }
        let api = Arc::new(Api::new(&base, Duration::from_secs(30))?);
        if apis.len() >= 64 {
            apis.clear();
        }
        apis.insert(base, api.clone());
        Ok(api)
    }

    /// A token of the bot, from the organization's tenant, kept until shortly before it expires.
    async fn access_token(&self) -> Result<Zeroizing<String>, Error> {
        let mut slot = self.token.lock().await;
        if let Some((until, t)) = slot.as_ref()
            && Instant::now() < *until
        {
            return Ok(t.clone());
        }
        let res = self
            .login
            .client()
            .await?
            .post(self.login.url(&format!("/{}/oauth2/v2.0/token", self.tenant_id)))
            .form_body(&[
                ("grant_type", "client_credentials"),
                ("client_id", self.app_id.as_str()),
                ("client_secret", self.password.as_str()),
                ("scope", SCOPE),
            ])
            .send()
            .await
            .map_err(|_| unavailable("Microsoft"))?;
        if !res.status().is_success() {
            return Err(Error::new(
                ErrorKind::Forbidden,
                "Microsoft refused the app id or its password.",
            ));
        }
        let v: Value = res.json().await.map_err(|_| unavailable("Microsoft"))?;
        let token = Zeroizing::new(
            v["access_token"]
                .as_str()
                .ok_or_else(|| unavailable("Microsoft"))?
                .to_owned(),
        );
        let life = v["expires_in"]
            .as_u64()
            .unwrap_or(3600)
            .saturating_sub(300)
            .max(60);
        *slot = Some((Instant::now() + Duration::from_secs(life), token.clone()));
        Ok(token)
    }

    async fn call(&self, method: &str, conversation: &str, rest: &str, body: &Value) -> Result<Value, Error> {
        let token = self.access_token().await?;
        let api = self.api_for(&self.service_of(conversation).await).await?;
        let url = api.url(&format!(
            "/v3/conversations/{}/activities{rest}",
            segment(conversation)
        ));
        let client = api.client().await?;
        let request = match method {
            "PUT" => client.put(url),
            _ => client.post(url),
        };
        let res = request
            .bearer_auth(token.as_str())
            .json(body)
            .send()
            .await
            .map_err(|_| unavailable("Microsoft Teams"))?;
        let status = res.status();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        // 403 MessageWritesBlocked: the person removed or blocked the app.
        let kind = match status.as_u16() {
            429 => ErrorKind::RateLimited,
            403 => ErrorKind::Conflict,
            401 => ErrorKind::Forbidden,
            404 => ErrorKind::NotFound,
            400 | 413 => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!("Microsoft Teams refused the message ({status})."),
        ))
    }
}

fn activity_id(id: &str) -> Result<&str, Error> {
    if id.is_empty() || id.len() > 200 || id.contains(['/', '?', '#']) {
        return Err(Error::field("message_ref", "invalid"));
    }
    Ok(id)
}

impl ChatChannel for Teams {
    fn channel(&self) -> Channel {
        Channel::TEAMS
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let v = self.call("POST", to, "", &activity(out)).await?;
            Ok(v["id"].as_str().unwrap_or_default().to_owned())
        })
    }

    /// Every call carries a token of the Bot Framework for this bot.
    fn receive<'a>(&'a self, hook: &'a Hook<'a>) -> Fut<'a, Result<HookReply, Error>> {
        Box::pin(async move {
            let refused = || Error::new(ErrorKind::Unauthenticated, "Invalid or missing token.");
            if hook.get {
                return Err(Error::not_found());
            }
            let token = hook
                .header("authorization")
                .and_then(|h| h.strip_prefix("Bearer "))
                .ok_or_else(refused)?;
            let (claims, key) = self
                .keys
                .verify(token, OffsetDateTime::now_utc().unix_timestamp())
                .await?;
            let a: Value = serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
            if !self.trusted(&claims, &key.endorsements, &a) {
                return Err(refused());
            }
            let Some(inbound) = self.parse(&a) else {
                return Ok(HookReply::Updates(Vec::new()));
            };
            let service = a["serviceUrl"].as_str().unwrap_or_default();
            if !self.service_allowed(service) {
                return Err(Error::field("serviceUrl", "invalid"));
            }
            self.remember(&inbound.from, service).await;
            Ok(HookReply::Updates(vec![inbound]))
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.access_token().await.map(|_| ()) })
    }

    /// Opens a chat with the bot, the code written.
    fn link_url<'a>(&'a self, code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            Some(format!(
                "https://teams.microsoft.com/l/chat/0/0?users=28:{}&message=link%20{code}",
                self.app_id
            ))
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            if png.len() > MAX_PICTURE {
                return Err(Error::new(
                    ErrorKind::Conflict,
                    "The picture is too large for Teams.",
                ));
            }
            let body = json!({ "type": "message", "text": caption, "attachments": [{
                "contentType": "image/png", "name": "chart.png",
                "contentUrl": format!("data:image/png;base64,{}", STANDARD.encode(png)) }] });
            self.call("POST", to, "", &body).await.map(|_| ())
        })
    }

    /// The card is replaced by a message that says what was chosen.
    fn settle<'a>(&'a self, to: &'a str, message_ref: &'a str, text: &'a str) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let id = activity_id(message_ref)?;
            let mut body = activity(&Outgoing::text(text));
            body["id"] = json!(id);
            self.call("PUT", to, &format!("/{}", segment(id)), &body)
                .await
                .map(|_| ())
        })
    }

    fn typing<'a>(&'a self, to: &'a str) -> Fut<'a, ()> {
        Box::pin(async move {
            let _ = self.call("POST", to, "", &json!({ "type": "typing" })).await;
        })
    }
}

#[cfg(test)]
mod tests {
    use bragnan_core::redact::Secret;

    use super::*;
    use crate::Button;
    use crate::jwt::test_keys;

    const APP: &str = "11111111-2222-3333-4444-555555555555";
    const TENANT: &str = "aaaaaaaa-0000-0000-0000-000000000001";

    fn bot() -> Teams {
        Teams::new(&TeamsConfig {
            app_id: APP.into(),
            app_password: Secret::new("p".into()),
            tenant_id: TENANT.into(),
            login_url: "https://login.microsoftonline.com".into(),
            openid_url: DEFAULT_OPENID.into(),
        })
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn message(text: &str) -> Value {
        json!({ "type": "message", "id": "1700000000001", "channelId": "msteams",
            "serviceUrl": "https://smba.trafficmanager.net/emea/",
            "from": { "id": "29:1abc", "name": "Ada", "aadObjectId": "u1" },
            "conversation": { "id": "a:1Xyz-personal", "conversationType": "personal", "tenantId": TENANT },
            "recipient": { "id": format!("28:{APP}") }, "locale": "fr-FR", "text": text,
            "channelData": { "tenant": { "id": TENANT } } })
    }

    #[tokio::test]
    async fn only_the_bot_frameworks_token_for_this_bot_and_tenant_passes() {
        let microsoft = test_keys::pair();
        let mut teams = bot();
        teams.keys = KeySet::fixed(test_keys::jwks(&microsoft, "m1", &["msteams"]));
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let claims = json!({ "iss": ISSUER, "aud": APP, "exp": now + 3600, "nbf": now - 5,
                             "serviceUrl": "https://smba.trafficmanager.net/emea/" });
        let body = message("link ABCD").to_string();
        let headers = vec![(
            "authorization".to_owned(),
            format!("Bearer {}", test_keys::token(&microsoft, "m1", &claims)),
        )];
        let hook = Hook {
            at: None,
            get: false,
            headers: &headers,
            query: &[],
            body: body.as_bytes(),
        };
        let got = teams.receive(&hook).await.unwrap_or_else(|e| panic!("{e}"));
        let HookReply::Updates(updates) = got else {
            panic!("updates");
        };
        assert_eq!(updates[0].from, "a:1Xyz-personal");
        assert_eq!(updates[0].locale(), "fr");
        assert_eq!(
            teams.service_of("a:1Xyz-personal").await,
            "https://smba.trafficmanager.net/emea/"
        );
        // Another bot, another issuer, another service address than the token's.
        for (field, value) in [
            ("aud", json!("99999999-2222-3333-4444-555555555555")),
            ("iss", json!("https://sts.windows.net/x/")),
            ("serviceUrl", json!("https://smba.trafficmanager.net/amer/")),
        ] {
            let mut bad = claims.clone();
            bad[field] = value;
            let headers = vec![(
                "authorization".to_owned(),
                format!("Bearer {}", test_keys::token(&microsoft, "m1", &bad)),
            )];
            assert!(
                teams
                    .receive(&Hook {
                        headers: &headers,
                        ..hook
                    })
                    .await
                    .is_err(),
                "{field}"
            );
        }
        // A key not endorsed for Teams.
        let mut other = bot();
        other.keys = KeySet::fixed(test_keys::jwks(&microsoft, "m1", &["skype"]));
        assert!(other.receive(&hook).await.is_err());
        assert!(teams.receive(&Hook { headers: &[], ..hook }).await.is_err());
    }

    #[test]
    fn only_personal_chats_of_the_tenant_are_read() {
        let teams = bot();
        let got = teams
            .parse(&message("<p>Hello&nbsp;<b>you</b></p>"))
            .unwrap_or_else(|| panic!("a message"));
        assert!(matches!(&got.kind, Kind::Text { text, name } if text == "Hello you" && name == "Ada"));
        let mut other_tenant = message("hi");
        other_tenant["channelData"]["tenant"]["id"] = json!("bbbbbbbb-0000-0000-0000-000000000002");
        assert_eq!(teams.parse(&other_tenant), None);
        let mut channel = message("hi");
        channel["conversation"]["conversationType"] = json!("channel");
        assert_eq!(teams.parse(&channel), None);
        let mut pressed = message("");
        pressed["value"] = json!({ "bragnan": "a:1:y" });
        pressed["replyToId"] = json!("1699999999999");
        assert!(
            matches!(teams.parse(&pressed).map(|i| i.kind), Some(Kind::Button { data, message_ref: Some(r), .. }) if data == "a:1:y" && r == "1699999999999")
        );
    }

    #[test]
    fn answers_go_only_to_microsoft() {
        let teams = bot();
        for good in [
            "https://smba.trafficmanager.net/emea/",
            "https://smba.infra.gcc.teams.microsoft.com/",
            "https://smba.infra.gov.teams.microsoft.us/",
        ] {
            assert!(teams.service_allowed(good), "{good}");
        }
        for bad in [
            "http://smba.trafficmanager.net/emea/",
            "https://smba.trafficmanager.net.evil.test/",
            "https://eviltrafficmanager.net/",
            "https://user@smba.trafficmanager.net/",
            "not a url",
        ] {
            assert!(!teams.service_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn answers_to_press_are_a_card() {
        let out = Outgoing {
            buttons: vec![Button {
                label: "Allow".into(),
                data: "a:1:y".into(),
            }],
            ..Outgoing::markdown("May I **send** it?")
        };
        let a = activity(&out);
        assert!(a.get("text").is_none());
        let card = &a["attachments"][0]["content"];
        assert_eq!(card["body"][0]["text"], "May I **send** it?");
        assert_eq!(card["actions"][0]["data"]["bragnan"], "a:1:y");
        assert_eq!(activity(&Outgoing::text("hi"))["text"], "hi");
        assert!(activity_id("1699999999999").is_ok() && activity_id("../x").is_err());
    }
}
