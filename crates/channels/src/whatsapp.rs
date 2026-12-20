//! WhatsApp Business through Meta's Cloud API
//! (<https://developers.facebook.com/docs/whatsapp/cloud-api>). Opt-in only: a person writes to the
//! business number with their link code first. Messages arrive by a webhook signed with the app
//! secret. Free-form replies are only allowed within 24 hours of the person's last message;
//! outside that window only an approved template can be sent.

use std::time::Duration;

use aws_lc_rs::hmac;
use bragnan_core::config::WhatsAppConfig;
use bragnan_core::error::{Error, ErrorKind};
use serde_json::{Value, json};

use crate::{Api, Inbound, Outgoing, bounded, unavailable};

/// Interactive messages allow at most 3 reply buttons, 20 characters per title, 1,024 characters
/// of body and 256 characters of id.
const MAX_BUTTONS: usize = 3;
const MAX_TITLE: usize = 20;
const MAX_BODY: usize = 1024;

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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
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
        let ok = mode == Some("subscribe")
            && token.is_some_and(|t| {
                aws_lc_rs::constant_time::verify_slices_are_equal(t.as_bytes(), self.verify_token.as_bytes())
                    .is_ok()
            });
        if ok { challenge } else { None }
    }

    /// Checks `X-Hub-Signature-256` (`sha256=<hex HMAC-SHA256 of the raw body>`).
    pub fn signed(&self, body: &[u8], header: Option<&str>) -> bool {
        let Some(given) = header.and_then(|h| h.strip_prefix("sha256=")) else {
            return false;
        };
        let key = hmac::Key::new(hmac::HMAC_SHA256, self.app_secret.as_bytes());
        let expected = hex(hmac::sign(&key, body).as_ref());
        aws_lc_rs::constant_time::verify_slices_are_equal(
            expected.as_bytes(),
            given.to_ascii_lowercase().as_bytes(),
        )
        .is_ok()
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
                    Some("interactive") => m["interactive"]["button_reply"]["id"].as_str(),
                    Some("button") => m["button"]["payload"].as_str(),
                    _ => None,
                };
                out.push(match (m["type"].as_str(), button) {
                    (_, Some(data)) => Inbound::Button {
                        update_id,
                        from: from_s,
                        data: data.to_owned(),
                        callback_id: None,
                        message_ref: m["context"]["id"].as_str().map(str::to_owned),
                    },
                    (Some("text"), None) => Inbound::Text {
                        update_id,
                        name: name_of(from),
                        from: from_s,
                        text: m["text"]["body"].as_str().unwrap_or_default().to_owned(),
                    },
                    _ => Inbound::Other {
                        update_id,
                        from: from_s,
                    },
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

    async fn post(&self, body: Value) -> Result<String, Error> {
        let client = self.api.client().await?;
        let res = client
            .post(self.api.url(&format!("/{}/messages", self.phone_number_id)))
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await
            .map_err(|_| unavailable("WhatsApp"))?;
        let status = res.status();
        let v: Value = res.json().await.map_err(|_| unavailable("WhatsApp"))?;
        if status.is_success() {
            return Ok(v["messages"][0]["id"].as_str().unwrap_or_default().to_owned());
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

    /// A free-form message (text, or text with up to three reply buttons).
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
        let body: String = text.chars().take(MAX_BODY).collect();
        let buttons: Vec<Value> = out
            .buttons
            .iter()
            .take(MAX_BUTTONS)
            .map(|b| {
                json!({ "type": "reply", "reply": {
                    "id": b.data, "title": b.label.chars().take(MAX_TITLE).collect::<String>() } })
            })
            .collect();
        self.post(
            json!({ "messaging_product": "whatsapp", "recipient_type": "individual", "to": to,
                          "type": "interactive", "interactive": { "type": "button",
                          "body": { "text": body }, "action": { "buttons": buttons } } }),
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
    use bragnan_core::redact::Secret;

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
                { "id": "wamid.3", "from": "33612345678", "type": "image", "image": {} },
                { "id": "wamid.4", "from": "+336", "type": "text", "text": { "body": "x" } }
              ] } },
            { "field": "messages", "value": { "metadata": { "phone_number_id": "9999" },
              "messages": [{ "id": "wamid.5", "from": "1", "type": "text", "text": { "body": "other number" } }] } },
            { "field": "messages", "value": { "metadata": { "phone_number_id": "1055" }, "statuses": [{}] } }
        ] }] });
        let got = w.parse(&payload);
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(
            got[0],
            Inbound::Text {
                update_id: "wamid.1".into(),
                from: "33612345678".into(),
                name: "Ada".into(),
                text: "link ABCD".into()
            }
        );
        assert!(
            matches!(&got[1], Inbound::Button { data, message_ref: Some(r), .. } if data == "a:1:y" && r == "wamid.0")
        );
        assert!(matches!(&got[2], Inbound::Other { .. }));
    }
}
