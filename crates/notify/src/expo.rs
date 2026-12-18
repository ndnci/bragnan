//! Notifications to the mobile app through Expo's push service (MO-001, ADR-0033). The message
//! holds a generic line in the person's language and identifiers only: Expo, Apple and Google
//! learn that something happened, never what. The app then fetches the notification itself.

use std::time::Duration;

use bragnan_core::redact::Secret;
use bragnan_net::Policy;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::webpush::{Outcome, Urgency};

/// Where and how to send.
#[derive(Clone)]
pub struct ExpoPush {
    pub url: String,
    pub access_token: Option<Secret<String>>,
    /// `PublicOnly` in production; tests send to a local server.
    pub policy: Policy,
}

/// One content-free message to one phone.
pub struct Message<'a> {
    pub token: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub instance_id: Uuid,
    /// The notification to open (none for a subject's daily digest).
    pub notification_id: Option<Uuid>,
    /// Its subject (ADR-0068): the app opens it when the person taps the notification.
    pub subject_id: Option<Uuid>,
    pub urgency: Urgency,
    pub collapse: Option<String>,
}

/// The request body Expo expects (one message).
pub fn body(m: &Message<'_>) -> Value {
    let mut msg = json!({
        "to": m.token,
        "title": m.title,
        "body": m.body,
        "data": data(m),
        "sound": "default",
        "channelId": "default",
        "ttl": 24 * 3600,
        "priority": if m.urgency == Urgency::Low { "normal" } else { "high" },
    });
    if let Some(c) = &m.collapse {
        msg["collapseId"] = json!(c);
        msg["tag"] = json!(c);
    }
    json!([msg])
}

/// Identifiers only: the instance, and the notification or subject to open.
fn data(m: &Message<'_>) -> Value {
    let mut d = json!({ "instance": m.instance_id });
    if let Some(n) = m.notification_id {
        d["notification"] = json!(n);
    }
    if let Some(s) = m.subject_id {
        d["subject"] = json!(s);
    }
    d
}

/// Sends one message and reads Expo's ticket; also returns the status Expo answered with.
pub async fn send(cfg: &ExpoPush, m: &Message<'_>) -> (Outcome, Option<u16>) {
    let Ok(url) = bragnan_net::validate_url(&cfg.url) else {
        return (Outcome::Failed("invalid_endpoint"), None);
    };
    let client = match bragnan_net::client_for(&url, cfg.policy, Duration::from_secs(15)).await {
        Ok(c) => c,
        Err(bragnan_net::NetError::Unresolvable) => return (Outcome::Retry("unreachable"), None),
        Err(_) => return (Outcome::Failed("forbidden_endpoint"), None),
    };
    let mut req = client
        .post(url)
        .header("Accept", "application/json")
        .json(&body(m));
    if let Some(t) = &cfg.access_token {
        req = req.bearer_auth(t.expose());
    }
    let resp = match req.send().await {
        Ok(r) => r,
        Err(_) => return (Outcome::Retry("unreachable"), None),
    };
    let status = resp.status().as_u16();
    let outcome = match status {
        200..=299 => match resp.json::<Value>().await {
            Ok(v) => ticket(&v),
            Err(_) => Outcome::Retry("bad_response"),
        },
        429 => Outcome::Retry("rate_limited"),
        500..=599 => Outcome::Retry("server_error"),
        401 | 403 => Outcome::Failed("unauthorized"),
        _ => Outcome::Failed("rejected"),
    };
    (outcome, Some(status))
}

/// Reads the ticket of the single message sent (`{"data": [{"status": "ok"|"error", ...}]}`).
pub fn ticket(v: &Value) -> Outcome {
    let t = &v["data"][0];
    match t["status"].as_str() {
        Some("ok") => Outcome::Delivered,
        Some("error") => match t["details"]["error"].as_str() {
            // The app was removed or the token replaced: forget it.
            Some("DeviceNotRegistered") => Outcome::Gone,
            Some("MessageRateExceeded") => Outcome::Retry("rate_limited"),
            Some("MessageTooBig") => Outcome::Failed("too_large"),
            Some("InvalidCredentials") => Outcome::Failed("unauthorized"),
            _ => Outcome::Failed("rejected"),
        },
        _ => Outcome::Retry("bad_response"),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn the_message_holds_no_content() {
        let n = Uuid::now_v7();
        let i = Uuid::now_v7();
        let s = Uuid::now_v7();
        let b = body(&Message {
            token: "ExponentPushToken[abcdefghijklmnop]",
            title: "Bragnan",
            body: "You have a new notification.",
            instance_id: i,
            notification_id: Some(n),
            subject_id: Some(s),
            urgency: Urgency::High,
            collapse: Some("g1".into()),
        });
        let m = &b[0];
        assert_eq!(m["to"], "ExponentPushToken[abcdefghijklmnop]");
        assert_eq!(m["data"], json!({"instance": i, "notification": n, "subject": s}));
        assert_eq!(m["priority"], "high");
        assert_eq!(m["collapseId"], "g1");
        let keys: Vec<&String> = m.as_object().unwrap().keys().collect();
        assert!(!keys.iter().any(|k| *k == "subtitle" || *k == "categoryId"));
    }

    #[test]
    fn tickets_say_what_to_do_with_the_token() {
        assert_eq!(
            ticket(&json!({"data": [{"status": "ok", "id": "x"}]})),
            Outcome::Delivered
        );
        assert_eq!(
            ticket(&json!({"data": [{"status": "error", "details": {"error": "DeviceNotRegistered"}}]})),
            Outcome::Gone
        );
        assert_eq!(
            ticket(&json!({"data": [{"status": "error", "details": {"error": "MessageRateExceeded"}}]})),
            Outcome::Retry("rate_limited")
        );
        assert_eq!(ticket(&json!({"errors": []})), Outcome::Retry("bad_response"));
    }
}
