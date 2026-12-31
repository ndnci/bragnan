// Twilio's example signature. cspell:ignore KCTR
//! Text messages through Twilio (ADR-0103, <https://www.twilio.com/docs/messaging>). Twilio calls
//! the webhook with a form signed with the account's auth token (`X-Twilio-Signature`: the
//! webhook address and the sorted fields, HMAC-SHA1, base64) and expects TwiML back; answers are
//! sent with the Messages API. Twilio keeps STOP, START, HELP and a few other words for itself
//! and answers them alone, so commands are written with a slash there (`/help`), and `/unlink` unlinks. Text messages carry neither
//! buttons (answers are numbered) nor pictures.

use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::hmac;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::config::{Config, SmsConfig};
use bragnan_core::error::{Error, ErrorKind};
use serde_json::Value;

use crate::channel::{About, Channel, ChatChannel, Fut, Hook, HookReply};
use crate::{Api, Attached, FormBody, Inbound, Kind, Outgoing, unavailable, webhook_url};

pub static ABOUT: About = About {
    id: "sms",
    title: "SMS",
    two_way: true,
    confirmed: false,
    setting: "sms",
    secret_field: "auth_token",
    link: "link {code}",
    // Twilio answers STOP itself and stops delivering to the person (ADR-0103).
    stop: "/unlink",
    // Twilio also answers a bare HELP itself: with the slash, the word reaches Bragnan.
    slash: "/",
    files: true,
    groups: false,
    topics: "",
    window_hours: None,
    // Each text message is paid for.
    batches: true,
    buttons: false,
    callback: true,
    build,
};

fn build(cfg: &Config) -> Result<Option<Arc<dyn ChatChannel>>, Error> {
    Ok(match &cfg.sms {
        Some(c) => Some(Arc::new(Sms::new(c, &cfg.public_url)?)),
        None => None,
    })
}

/// Twilio takes at most 1,600 characters in one message.
const MAX_BODY: usize = 1600;

/// What Twilio expects back: no message.
const EMPTY_TWIML: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Response></Response>"#;

pub struct Sms {
    api: Api,
    account_sid: String,
    auth_token: String,
    from: String,
    /// The address Twilio calls, signed with every call.
    webhook: String,
}

impl std::fmt::Debug for Sms {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sms").finish_non_exhaustive()
    }
}

impl Sms {
    pub fn new(cfg: &SmsConfig, public_url: &str) -> Result<Self, Error> {
        Ok(Self {
            api: Api::new(&cfg.api_url, Duration::from_secs(30))?,
            account_sid: cfg.account_sid.clone(),
            auth_token: cfg.auth_token.expose().clone(),
            from: cfg.from.clone(),
            webhook: webhook_url(public_url, ABOUT.id),
        })
    }

    /// Checks `X-Twilio-Signature` for the fields of a form posted to `url`.
    pub fn signed(&self, url: &str, fields: &[(String, String)], header: Option<&str>) -> bool {
        let Some(given) = header else {
            return false;
        };
        let mut sorted: Vec<&(String, String)> = fields.iter().collect();
        sorted.sort();
        let mut data = url.to_owned();
        for (k, v) in sorted {
            data.push_str(k);
            data.push_str(v);
        }
        let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, self.auth_token.as_bytes());
        let expected = STANDARD.encode(hmac::sign(&key, data.as_bytes()).as_ref());
        aws_lc_rs::constant_time::verify_slices_are_equal(expected.as_bytes(), given.as_bytes()).is_ok()
    }

    /// The message of a webhook call, unless Twilio handled it (an opt-out word).
    pub fn parse(fields: &[(String, String)]) -> Option<Inbound> {
        let get = |name: &str| fields.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
        if get("OptOutType").is_some() {
            return None;
        }
        let (sid, from) = (get("MessageSid")?, get("From")?);
        let number =
            from.len() <= 20 && from.starts_with('+') && from[1..].chars().all(|c| c.is_ascii_digit());
        if !number || sid.len() > 64 {
            return None;
        }
        let body = get("Body").unwrap_or_default().trim();
        let count: usize = get("NumMedia").and_then(|n| n.parse().ok()).unwrap_or(0);
        let files = (0..count.min(10)).filter_map(|i| {
            let mime = get(&format!("MediaContentType{i}"));
            Some(Attached::new(get(&format!("MediaUrl{i}")))?.typed(mime))
        });
        let kind = Kind::said("", body, files.collect());
        // A text message says nothing of the language its writer uses.
        Some(Inbound {
            at: crate::At::default(),
            update_id: sid.to_owned(),
            from: from.to_owned(),
            lang: None,
            kind,
        })
    }

    fn sender(&self) -> (&'static str, &str) {
        if self.from.starts_with("MG") {
            ("MessagingServiceSid", &self.from)
        } else {
            ("From", &self.from)
        }
    }

    async fn call(&self, path: &str, form: Option<&[(&str, &str)]>) -> Result<Value, Error> {
        let client = self.api.client().await?;
        let url = self
            .api
            .url(&format!("/2010-04-01/Accounts/{}{path}", self.account_sid));
        let request = match form {
            Some(fields) => client.post(url).form_body(fields),
            None => client.get(url),
        };
        let res = request
            .basic_auth(&self.account_sid, Some(&self.auth_token))
            .send()
            .await
            .map_err(|_| unavailable("Twilio"))?;
        let status = res.status();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(v);
        }
        // 21610: the person sent STOP; 21408 and 21211: a number Twilio cannot reach.
        let kind = match (status.as_u16(), v["code"].as_i64()) {
            (_, Some(21610)) => ErrorKind::Conflict,
            (429, _) | (_, Some(20429)) => ErrorKind::RateLimited,
            (401 | 403, _) => ErrorKind::Forbidden,
            (400, _) => ErrorKind::BadRequest,
            _ => ErrorKind::Unavailable,
        };
        Err(Error::new(
            kind,
            format!("Twilio refused the message ({status})."),
        ))
    }
}

impl ChatChannel for Sms {
    fn channel(&self) -> Channel {
        Channel::SMS
    }

    fn send<'a>(&'a self, to: &'a str, out: &'a Outgoing) -> Fut<'a, Result<String, Error>> {
        Box::pin(async move {
            let rich = out.rich_headed();
            let body: String = rich.text.chars().take(MAX_BODY).collect();
            let (field, from) = self.sender();
            let v = self
                .call(
                    "/Messages.json",
                    Some(&[("To", to), (field, from), ("Body", body.as_str())][..]),
                )
                .await?;
            Ok(v["sid"].as_str().unwrap_or_default().to_owned())
        })
    }

    /// Twilio posts a form signed for the webhook address, and wants TwiML back.
    fn webhook(&self, hook: &Hook<'_>) -> Result<HookReply, Error> {
        if hook.get {
            return Err(Error::not_found());
        }
        let fields: Vec<(String, String)> = url::form_urlencoded::parse(hook.body)
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if !self.signed(
            hook.at.unwrap_or(&self.webhook),
            &fields,
            hook.header("x-twilio-signature"),
        ) {
            return Err(Error::new(
                ErrorKind::Unauthenticated,
                "Invalid or missing signature.",
            ));
        }
        Ok(HookReply::Answer {
            updates: Self::parse(&fields).into_iter().collect(),
            content_type: "text/xml",
            body: EMPTY_TWIML,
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
            let (client, at) =
                crate::media::client_at(&file.id, &["api.twilio.com"], policy, "Twilio").await?;
            let res = client
                .get(at)
                .basic_auth(&self.account_sid, Some(&self.auth_token))
                .send()
                .await
                .map_err(|_| unavailable("Twilio"))?;
            // Twilio sends to where the file is, an address that opens it without our key.
            let elsewhere = res.headers().get("location").and_then(|l| l.to_str().ok());
            match elsewhere.filter(|_| res.status().is_redirection()) {
                Some(url) => crate::media::at_address(url, policy, "Twilio", max).await,
                None => crate::media::read(res, "Twilio", max).await,
            }
        })
    }

    fn check(&self) -> Fut<'_, Result<(), Error>> {
        Box::pin(async { self.call(".json", None).await.map(|_| ()) })
    }

    fn address(&self) -> Fut<'_, Option<String>> {
        Box::pin(async { self.from.starts_with('+').then(|| self.from.clone()) })
    }

    /// Opens a new text message to the number, with the code written.
    fn link_url<'a>(&'a self, code: &'a str) -> Fut<'a, Option<String>> {
        Box::pin(async move {
            self.from
                .starts_with('+')
                .then(|| format!("sms:{}?body=link%20{code}", self.from))
        })
    }
}

#[cfg(test)]
mod tests {
    use bragnan_core::redact::Secret;

    use super::*;

    fn sms(token: &str) -> Sms {
        Sms::new(
            &SmsConfig {
                // In parts: a whole Twilio-shaped identifier trips secret scanners.
                account_sid: concat!("AC", "0123456789abcdef", "0123456789abcdef").into(),
                auth_token: Secret::new(token.into()),
                from: "+15550001111".into(),
                api_url: "https://api.twilio.com".into(),
            },
            "https://b.example.test/",
        )
        .unwrap_or_else(|e| panic!("{e}"))
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn the_signature_is_the_one_twilio_documents() {
        // The example of Twilio's security documentation.
        let fields = pairs(&[
            ("CallSid", "CA1234567890ABCDE"),
            ("Caller", "+12349013030"),
            ("Digits", "1234"),
            ("From", "+12349013030"),
            ("To", "+18005551212"),
        ]);
        let url = "https://mycompany.com/myapp.php?foo=1&bar=2";
        let s = sms("12345");
        assert!(s.signed(url, &fields, Some("0/KCTR6DLpKmkAf8muzZqo1nDgQ=")));
        assert!(!s.signed(url, &fields, Some("0/KCTR6DLpKmkAf8muzZqo1nDgQ")));
        assert!(!s.signed(
            "https://mycompany.com/myapp.php",
            &fields,
            Some("0/KCTR6DLpKmkAf8muzZqo1nDgQ=")
        ));
        assert!(!s.signed(url, &fields[1..], Some("0/KCTR6DLpKmkAf8muzZqo1nDgQ=")));
        assert!(!s.signed(url, &fields, None));
        assert!(!sms("other").signed(url, &fields, Some("0/KCTR6DLpKmkAf8muzZqo1nDgQ=")));
    }

    #[test]
    fn a_signed_message_is_read_and_twiml_answered() {
        let s = sms("tok");
        let body = b"MessageSid=SM1&From=%2B33612345678&To=%2B15550001111&Body=link+ABCD&NumMedia=0";
        let fields: Vec<(String, String)> = url::form_urlencoded::parse(body)
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let mut sorted = fields.clone();
        sorted.sort();
        let mut data = "https://b.example.test/api/v1/channels/sms/webhook".to_owned();
        for (k, v) in &sorted {
            data.push_str(k);
            data.push_str(v);
        }
        let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, b"tok");
        let sig = STANDARD.encode(hmac::sign(&key, data.as_bytes()).as_ref());
        let headers = [("x-twilio-signature".to_owned(), sig)];
        let hook = Hook {
            at: None,
            get: false,
            headers: &headers,
            query: &[],
            body,
        };
        let got = ChatChannel::webhook(&s, &hook).unwrap_or_else(|e| panic!("{e}"));
        let HookReply::Answer {
            updates,
            content_type,
            body: twiml,
        } = got
        else {
            panic!("TwiML is answered");
        };
        assert_eq!((content_type, twiml), ("text/xml", EMPTY_TWIML));
        assert_eq!(
            updates,
            [Inbound {
                at: crate::At::default(),
                update_id: "SM1".into(),
                from: "+33612345678".into(),
                lang: None,
                kind: Kind::Text {
                    name: String::new(),
                    text: "link ABCD".into()
                }
            }]
        );
        let forged = Hook {
            body: b"MessageSid=SM1&From=%2B33600000000&Body=link+ABCD",
            ..hook
        };
        assert!(ChatChannel::webhook(&s, &forged).is_err());

        // Twilio signs the address it calls, which may be another domain of the instance (ADR-0265).
        let old = "https://old.example.test/api/v1/channels/sms/webhook";
        let data = data.replace("https://b.example.test/api/v1/channels/sms/webhook", old);
        let sig = STANDARD.encode(hmac::sign(&key, data.as_bytes()).as_ref());
        let headers = [("x-twilio-signature".to_owned(), sig)];
        let by_the_old = Hook {
            at: Some(old),
            headers: &headers,
            ..hook
        };
        assert!(ChatChannel::webhook(&s, &by_the_old).is_ok());
        assert!(
            ChatChannel::webhook(
                &s,
                &Hook {
                    at: None,
                    ..by_the_old
                }
            )
            .is_err()
        );
    }

    #[test]
    fn what_twilio_answers_itself_is_left_alone() {
        let opted_out = pairs(&[
            ("MessageSid", "SM2"),
            ("From", "+33612345678"),
            ("Body", "STOP"),
            ("OptOutType", "STOP"),
        ]);
        assert_eq!(Sms::parse(&opted_out), None);
        let picture = pairs(&[("MessageSid", "SM3"), ("From", "+33612345678"), ("NumMedia", "1")]);
        assert!(matches!(Sms::parse(&picture).map(|i| i.kind), Some(Kind::Other)));
        let short_code = pairs(&[("MessageSid", "SM4"), ("From", "12345"), ("Body", "hi")]);
        assert_eq!(Sms::parse(&short_code), None);
    }
}
