// Sample text in another language, on purpose. cspell:ignore Choisir
//! WhatsApp Business through Meta's Cloud API
//! (<https://developers.facebook.com/docs/whatsapp/cloud-api>). Opt-in only: a person writes to the
//! business number with their link code first. Messages arrive by a webhook signed with the app
//! secret. Free-form replies are only allowed within 24 hours of the person's last message;
//! outside that window only an approved template can be sent.

use std::sync::Arc;
use std::time::Duration;

use bragnan_core::config::{Config, WhatsAppConfig};
use bragnan_core::error::{Error, ErrorKind};
use bragnan_net::reqwest::RequestBuilder;
use bragnan_net::reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply, Menus};
use crate::{Api, Attached, Inbound, Kind, Outgoing, bounded, short_label, unavailable, with_long_labels};

pub static ABOUT: About = About {
    id: "whatsapp",
    title: "WhatsApp",
    two_way: true,
    confirmed: true,
    setting: "whatsapp",
    secret_field: "access_token",
    link: "link {code}",
    stop: "/unlink",
    slash: "/",
    files: true,
    groups: false,
    topics: "",
    // Meta's customer service window.
    window_hours: Some(24),
    batches: true,
    buttons: true,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.whatsapp {
        Some(w) => Some(Arc::new(WhatsApp::new(w)?)),
        None => None,
    })
}

/// Interactive messages allow at most 3 reply buttons, 20 characters per title, 1,024 characters
/// of body and 256 characters of id.
const MAX_BUTTONS: usize = 3;
const MAX_TITLE: usize = 20;
const MAX_BODY: usize = 1024;
/// A list message allows 10 rows, 24 characters per title and 20 for what opens it.
const MAX_ROWS: usize = 10;
const MAX_ROW_TITLE: usize = 24;

pub struct WhatsApp {
    api: Api,
    phone_number_id: String,
    token: String,
    app_secret: String,
    verify_token: String,
    pub number: Option<String>,
    template: Option<(String, String)>,
}

impl std::fmt::Debug for WhatsApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WhatsApp").finish_non_exhaustive()
    }
}

impl WhatsApp {
    pub fn new(cfg: &WhatsAppConfig) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            phone_number_id: cfg.phone_number_id.clone(),
            token: cfg.access_token.expose().clone(),
            app_secret: cfg.app_secret.expose().clone(),
            verify_token: cfg.verify_token.expose().clone(),
            number: cfg.number.clone(),
            template: cfg.template.clone(),
        })
    }

    /// Meta's subscription check: the challenge to echo when the token matches.
    pub fn verify<'a>(
        &self,
        mode: Option<&str>,
        token: Option<&str>,
        challenge: Option<&'a str>,
    ) -> Option<&'a str> {
        crate::meta::verify(&self.verify_token, mode, token, challenge)
    }

    /// Checks `X-Hub-Signature-256` (`sha256=<hex HMAC-SHA256 of the raw body>`).
    pub fn signed(&self, body: &[u8], header: Option<&str>) -> bool {
        crate::meta::signed(&self.app_secret, body, header)
    }

    /// The messages in a webhook call addressed to this number (statuses and others are skipped).
    pub fn parse(&self, payload: &Value) -> Vec<Inbound> {
        let mut out = Vec::new();
        for change in payload["entry"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|e| e["changes"].as_array().into_iter().flatten())
        {
            let v = &change["value"];
            if change["field"].as_str() != Some("messages")
                || v["metadata"]["phone_number_id"].as_str() != Some(self.phone_number_id.as_str())
            {
                continue;
            }
            let name_of = |wa_id: &str| {
                v["contacts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|c| c["wa_id"].as_str() == Some(wa_id))
                    .and_then(|c| c["profile"]["name"].as_str())
                    .unwrap_or_default()
                    .chars()
                    .take(120)
                    .collect::<String>()
            };
            for m in v["messages"].as_array().into_iter().flatten() {
                let (Some(id), Some(from)) = (m["id"].as_str(), m["from"].as_str()) else {
                    continue;
                };
                if !from.chars().all(|c| c.is_ascii_digit()) || from.len() > 20 {
                    continue;
                }
                let (update_id, from_s) = (id.to_owned(), from.to_owned());
                let button = match m["type"].as_str() {
                    Some("interactive") => m["interactive"]["button_reply"]["id"]
                        .as_str()
                        .or_else(|| m["interactive"]["list_reply"]["id"].as_str()),
                    Some("button") => m["button"]["payload"].as_str(),
                    _ => None,
                };
                let kind = match (m["type"].as_str(), button) {
                    (_, Some(data)) => Kind::Button {
                        data: data.to_owned(),
                        callback_id: None,
                        message_ref: m["context"]["id"].as_str().map(str::to_owned),
                    },
                    (Some("text"), None) => Kind::Text {
                        name: name_of(from),
                        text: m["text"]["body"].as_str().unwrap_or_default().to_owned(),
                    },
                    (Some(t @ ("audio" | "image" | "video" | "document")), None) => {
                        let f = &m[t];
                        let file = Attached::new(f["id"].as_str()).map(|a| {
                            a.named(f["filename"].as_str())
                                .typed(f["mime_type"].as_str())
                                .spoken(f["voice"].as_bool() == Some(true))
                        });
                        let caption = f["caption"].as_str().unwrap_or_default();
                        Kind::said(&name_of(from), caption, file.into_iter().collect())
                    }
                    _ => Kind::Other,
                };
                // WhatsApp does not say which language the person uses.
                out.push(Inbound {
                    at: crate::At::default(),
                    update_id,
                    from: from_s,
                    lang: None,
                    kind,
                });
            }
        }
        out
    }

    /// Whether Meta knows this phone number and takes the token for it.
    pub async fn check(&self) -> Result<(), Error> {
        let client = self.api.client().await?;
        let res = client
            .get(self.api.url(&format!("/{}?fields=id", self.phone_number_id)))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| unavailable("WhatsApp"))?;
        match res.status().as_u16() {
            200..=299 => Ok(()),
            400..=499 => Err(Error::new(
                ErrorKind::Forbidden,
                "WhatsApp refused the number or the token.",
            )),
            _ => Err(unavailable("WhatsApp")),
        }
    }

    /// WhatsApp gives the address of a file, good for five minutes and only with our token.
    async fn file(&self, id: &str, max: usize) -> Result<Vec<u8>, Error> {
        let client = self.api.client().await?;
        let v: Value = client
            .get(self.api.url(&format!("/{}", crate::segment(id))))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| unavailable("WhatsApp"))?
            .json()
            .await
            .map_err(|_| unavailable("WhatsApp"))?;
        let url = v["url"].as_str().ok_or_else(|| unavailable("WhatsApp"))?;
        let meta = &["fbsbx.com", "facebook.com", "whatsapp.net"];
        let (client, at) = crate::media::client_at(url, meta, self.api.policy(), "WhatsApp").await?;
        let res = client
            .get(at)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|_| unavailable("WhatsApp"))?;
        crate::media::read(res, "WhatsApp", max).await
    }

    async fn post(&self, body: Value) -> Result<String, Error> {
        let v = self.ask("messages", |r| r.json(&body)).await?;
        Ok(v["messages"][0]["id"].as_str().unwrap_or_default().to_owned())
    }

    async fn ask(
        &self,
        what: &str,
        fill: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
    ) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let request = client
            .post(self.api.url(&format!("/{}/{what}", self.phone_number_id)))
            .bearer_auth(&self.token);
        let res = fill(request).send().await.map_err(|_| unavailable("WhatsApp"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("WhatsApp"))?;
        if status.is_success() {
            return Ok(v);
        }
        // 131047: more than 24 hours since the person's last message.
        let kind = match (status.as_u16(), v["error"]["code"].as_i64()) {
            (_, Some(131047)) => ErrorKind::Conflict,
            (429, _) | (_, Some(130429 | 131056)) => ErrorKind::RateLimited,
            (401 | 403, _) => ErrorKind::Forbidden,
            (400, _) => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!("WhatsApp refused the message ({status})."),
        ))
    }

    /// A picture with a few words under it: uploaded first, then sent by its id.
    pub async fn send_picture(&self, to: &str, png: Vec<u8>, caption: String) -> Result<(), Error> {
        let file = Part::bytes(png)
            .file_name("chart.png")
            .mime_str("image/png")
            .map_err(Error::internal)?;
        let form = Form::new()
            .text("messaging_product", "whatsapp")
            .text("type", "image/png")
            .part("file", file);
        let media = self.ask("media", |r| r.multipart(form)).await?;
        let mut image = json!({ "id": media["id"] });
        if !caption.is_empty() {
            image["caption"] = json!(caption);
        }
        self.post(
            json!({ "messaging_product": "whatsapp", "recipient_type": "individual", "to": to,
                          "type": "image", "image": image }),
        )
        .await
        .map(|_| ())
    }

    /// A free-form message: text, or text with up to three reply buttons, or a list of up to ten.
    pub async fn send(&self, to: &str, out: &Outgoing) -> Result<String, Error> {
        let text = with_heading(out);
        if out.buttons.is_empty() {
            return self
                .post(
                    json!({ "messaging_product": "whatsapp", "recipient_type": "individual", "to": to,
                              "type": "text", "text": { "body": bounded(&text), "preview_url": false } }),
                )
                .await;
        }
        self.post(
            json!({ "messaging_product": "whatsapp", "recipient_type": "individual", "to": to,
                          "type": "interactive", "interactive": interactive(&text, out) }),
        )
        .await
    }

    /// Whether a template is set up for messages outside the 24-hour window.
    pub fn has_template(&self) -> bool {
        self.template.is_some()
    }

    /// The approved template, with `text` as its one body parameter.
    pub async fn send_template(&self, to: &str, text: &str) -> Result<String, Error> {
        let Some((name, lang)) = &self.template else {
            return Err(Error::new(ErrorKind::Conflict, "No WhatsApp template is set up."));
        };
        let text: String = text.replace(['\n', '\t'], " ").chars().take(MAX_BODY).collect();
        self.post(json!({ "messaging_product": "whatsapp", "to": to, "type": "template",
                          "template": { "name": name, "language": { "code": lang },
                          "components": [{ "type": "body", "parameters": [{ "type": "text", "text": text }] }] } }))
            .await
    }
}

impl ChatChannel for WhatsApp {
    fn channel(&self) -> Channel {
        Channel::WHATSAPP
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(WhatsApp::send(self, to, out))
    }

    /// Meta checks the subscription with a `GET` and the verify token, then signs every `POST`
    /// with the app secret.
    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if let Some(reply) = crate::meta::check(hook, &self.verify_token, &self.app_secret)? {
            return Ok(reply);
        }
        let payload: Value =
            serde_json::from_slice(hook.body).map_err(|_| Error::field("body", "invalid"))?;
        Ok(HookReply::Updates(self.parse(&payload)))
    }

    fn fetch<'a>(
        &'a self,
        _from: &'a str,
        file: &'a Attached,
        max: usize,
    ) -> Fut<'a, Result<Vec<u8>, Error>> {
        Box::pin(async move { self.file(&file.id, max).await })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(WhatsApp::check(self))
    }

    /// The commands of a number (`conversational_automation`): one language, without any emoji.
    fn set_menu<'a>(&'a self, menus: &'a Menus) -> Fut<'a, Result<(), Error>> {
        Box::pin(async move {
            let Some((_, commands)) = menus.first() else {
                return Ok(());
            };
            let commands: Vec<Value> = commands
                .iter()
                .map(|c| json!({ "command_name": c.name, "command_description": c.title }))
                .collect();
            let body = json!({ "commands": commands });
            self.ask("conversational_automation", |r| r.json(&body))
                .await
                .map(|_| ())
        })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.number.as_ref().map(|n| format!("+{n}")) })
    }

    fn link_url<'a>(&'a self, code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            self.number
                .as_ref()
                .map(|n| format!("https://wa.me/{n}?text=link%20{code}"))
        })
    }

    fn send_picture<'a>(&'a self, to: &'a str, png: Vec<u8>, caption: String) -> Fut<'a, Result<(), Error>> {
        Box::pin(WhatsApp::send_picture(self, to, png, caption))
    }

    fn can_send_late(&self) -> bool {
        self.has_template()
    }

    fn send_late<'a>(&'a self, to: &'a str, text: &'a str) -> Fut<'a, Result<String, Error>> {
        Box::pin(self.send_template(to, text))
    }
}

/// Answers to press: three as buttons, more as a list that opens. A label longer than its place is
/// written in full in the text.
fn interactive(text: &str, out: &Outgoing) -> Value {
    let listed = out.buttons.len() > MAX_BUTTONS;
    let most = if listed { MAX_ROW_TITLE } else { MAX_TITLE };
    let short = |label: &str| short_label(label, most);
    let body: String = with_long_labels(text, &out.buttons, most)
        .chars()
        .take(MAX_BODY)
        .collect();
    if listed {
        let rows: Vec<Value> = out
            .buttons
            .iter()
            .take(MAX_ROWS)
            .map(|b| json!({ "id": b.data, "title": short(&b.label) }))
            .collect();
        let open: String = out.choose.unwrap_or("Choose").chars().take(MAX_TITLE).collect();
        return json!({ "type": "list", "body": { "text": body },
                       "action": { "button": open, "sections": [{ "rows": rows }] } });
    }
    let buttons: Vec<Value> = out
        .buttons
        .iter()
        .map(|b| json!({ "type": "reply", "reply": { "id": b.data, "title": short(&b.label) } }))
        .collect();
    json!({ "type": "button", "body": { "text": body }, "action": { "buttons": buttons } })
}

/// The text with the subject's name on its first line, in bold (`*name*`, WhatsApp's own
/// formatting; asterisks in the name are dropped so it stays one bold run).
pub fn with_heading(out: &Outgoing) -> String {
    let text = out.rich().whatsapp();
    match &out.heading {
        Some(h) => format!("*{}*\n{}", h.replace('*', ""), text),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::hmac;
    use bragnan_core::redact::Secret;

    use crate::hex;

    fn wa() -> WhatsApp {
        WhatsApp::new(&WhatsAppConfig {
            phone_number_id: "1055".into(),
            access_token: Secret::new("t".into()),
            app_secret: Secret::new("app-secret".into()),
            verify_token: Secret::new("verify-me".into()),
            number: Some("15550001111".into()),
            template: None,
            api_url: "https://graph.facebook.com/v23.0".into(),
        })
        .unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn the_subject_is_the_first_line_in_bold() {
        let out = Outgoing::text("• Applied at Acme").headed("Job *search*");
        assert_eq!(with_heading(&out), "*Job search*\n• Applied at Acme");
        assert_eq!(with_heading(&Outgoing::text("hi")), "hi");
    }

    #[test]
    fn answers_to_press_are_buttons_then_a_list() {
        let out = |labels: &[&str]| Outgoing {
            buttons: labels
                .iter()
                .map(|l| crate::Button {
                    label: (*l).to_owned(),
                    data: "c:1:0".into(),
                })
                .collect(),
            choose: Some("Choisir"),
            ..Outgoing::default()
        };
        let few = interactive("Which day?", &out(&["Friday", "The Sunday after the holidays"]));
        assert_eq!(few["type"], "button");
        assert_eq!(few["body"]["text"], "Which day?\n- The Sunday after the holidays");
        assert_eq!(
            few["action"]["buttons"][1]["reply"]["title"],
            "The Sunday after th…"
        );
        let many = interactive("Which day?", &out(&["1", "2", "3", "4"]));
        assert_eq!(
            (many["type"].as_str(), many["action"]["button"].as_str()),
            (Some("list"), Some("Choisir"))
        );
        assert_eq!(many["action"]["sections"][0]["rows"][3]["title"], "4");
    }

    #[test]
    fn webhooks_must_be_signed_with_the_app_secret() {
        let w = wa();
        let body = br#"{"object":"whatsapp_business_account"}"#;
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"app-secret");
        let good = format!("sha256={}", hex(hmac::sign(&key, body).as_ref()));
        assert!(w.signed(body, Some(&good)));
        assert!(w.signed(
            body,
            Some(&good.to_ascii_uppercase().replace("SHA256=", "sha256="))
        ));
        assert!(!w.signed(b"{}", Some(&good)));
        assert!(!w.signed(body, Some("sha256=00")));
        assert!(!w.signed(body, None));
        assert_eq!(
            w.verify(Some("subscribe"), Some("verify-me"), Some("42")),
            Some("42")
        );
        assert_eq!(w.verify(Some("subscribe"), Some("nope"), Some("42")), None);
        let query = [
            ("hub.mode".to_owned(), "subscribe".to_owned()),
            ("hub.verify_token".to_owned(), "verify-me".to_owned()),
            ("hub.challenge".to_owned(), "1158201444".to_owned()),
        ];
        let check = Hook {
            at: None,
            get: true,
            headers: &[],
            query: &query,
            body: b"",
        };
        assert_eq!(
            ChatChannel::webhook(&w, &check).ok(),
            Some(HookReply::Echo("1158201444".into()))
        );
        let headers = [("x-hub-signature-256".to_owned(), good.clone())];
        let post = Hook {
            at: None,
            get: false,
            headers: &headers,
            query: &[],
            body,
        };
        assert_eq!(
            ChatChannel::webhook(&w, &post).ok(),
            Some(HookReply::Updates(Vec::new()))
        );
        let unsigned = Hook { headers: &[], ..post };
        assert!(ChatChannel::webhook(&w, &unsigned).is_err());
    }

    #[test]
    fn messages_for_this_number_are_read() {
        let w = wa();
        let payload = json!({ "object": "whatsapp_business_account", "entry": [{ "changes": [
            { "field": "messages", "value": { "metadata": { "phone_number_id": "1055" },
              "contacts": [{ "wa_id": "33612345678", "profile": { "name": "Ada" } }],
              "messages": [
                { "id": "wamid.1", "from": "33612345678", "type": "text", "text": { "body": "link ABCD" } },
                { "id": "wamid.2", "from": "33612345678", "type": "interactive",
                  "interactive": { "type": "button_reply", "button_reply": { "id": "a:1:y", "title": "Allow" } },
                  "context": { "id": "wamid.0" } },
                { "id": "wamid.6", "from": "33612345678", "type": "interactive",
                  "interactive": { "type": "list_reply", "list_reply": { "id": "c:1:4", "title": "Five" } } },
                { "id": "wamid.3", "from": "33612345678", "type": "image", "image": {} },
                { "id": "wamid.4", "from": "+336", "type": "text", "text": { "body": "x" } }
              ] } },
            { "field": "messages", "value": { "metadata": { "phone_number_id": "9999" },
              "messages": [{ "id": "wamid.5", "from": "1", "type": "text", "text": { "body": "other number" } }] } },
            { "field": "messages", "value": { "metadata": { "phone_number_id": "1055" }, "statuses": [{}] } }
        ] }] });
        let got = w.parse(&payload);
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(
            got[0],
            Inbound {
                at: crate::At::default(),
                update_id: "wamid.1".into(),
                from: "33612345678".into(),
                lang: None,
                kind: Kind::Text {
                    name: "Ada".into(),
                    text: "link ABCD".into()
                }
            }
        );
        assert!(
            matches!(&got[1].kind, Kind::Button { data, message_ref: Some(r), .. } if data == "a:1:y" && r == "wamid.0")
        );
        assert!(matches!(&got[2].kind, Kind::Button { data, .. } if data == "c:1:4"));
        assert!(matches!(&got[3].kind, Kind::Other));
    }
}
