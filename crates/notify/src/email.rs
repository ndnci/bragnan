//! Email delivery from the instance's outgoing email ([`crate::outgoing`]).
//!
//! Connections, encryption and sign-in are those of `bragnan_mail::smtp`: the server's addresses
//! are checked, STARTTLS is required when chosen (never opportunistic) and certificates are
//! verified. Messages are plain text and marked as automatic.

use std::future::Future;
use std::pin::Pin;

use bragnan_core::error::Error;
use lettre::message::header::{ContentType, HeaderName, HeaderValue};
use lettre::message::{Mailbox, Message};

use crate::outgoing::Account;

/// An email to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
}

/// Why a send failed: worth retrying, or not. The codes are those of `bragnan_mail::fail`
/// (`auth_failed`, `unreachable`, `tls`…), `invalid_address` or `invalid_message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    Retry(&'static str),
    Failed(&'static str),
}

impl SendError {
    pub fn code(&self) -> &'static str {
        match self {
            SendError::Retry(c) | SendError::Failed(c) => c,
        }
    }
}

/// The server may answer better later, unless it refused the sign-in or the message, or the
/// account may not be used at all.
fn failure(e: &Error) -> SendError {
    match e.fields.first().map(|f| f.code.as_str()) {
        Some("auth_failed") => SendError::Failed("auth_failed"),
        Some("rejected") => SendError::Failed("rejected"),
        Some("not_allowed") => SendError::Failed("not_allowed"),
        Some("tls_required") => SendError::Failed("tls_required"),
        Some("invalid") => SendError::Failed("invalid_host"),
        Some("tls") => SendError::Retry("tls"),
        Some("unreachable") => SendError::Retry("unreachable"),
        _ => SendError::Retry("protocol"),
    }
}

pub type SendFuture<'a> = Pin<Box<dyn Future<Output = Result<(), SendError>> + Send + 'a>>;

/// Something that sends email: SMTP in production, a recorder in tests.
pub trait Mailer: Send + Sync {
    fn send<'a>(&'a self, email: &'a Email) -> SendFuture<'a>;
}

/// Sends from one account.
pub struct SmtpMailer {
    account: Account,
}

impl SmtpMailer {
    pub fn new(account: Account) -> Self {
        Self { account }
    }
}

fn message(from: &Mailbox, email: &Email) -> Result<Message, SendError> {
    let to: Mailbox = email
        .to
        .parse()
        .map_err(|_| SendError::Failed("invalid_address"))?;
    let mut msg = Message::builder()
        .from(from.clone())
        .to(to)
        .subject(email.subject.clone())
        .header(ContentType::TEXT_PLAIN)
        .body(email.text.clone())
        .map_err(|_| SendError::Failed("invalid_message"))?;
    // RFC 3834: automatic message, so auto-responders stay quiet.
    msg.headers_mut().insert_raw(HeaderValue::new(
        HeaderName::new_from_ascii_str("Auto-Submitted"),
        "auto-generated".into(),
    ));
    Ok(msg)
}

impl Mailer for SmtpMailer {
    fn send<'a>(&'a self, email: &'a Email) -> SendFuture<'a> {
        Box::pin(async move {
            let a = &self.account;
            let msg = message(&a.from, email)?;
            bragnan_mail::smtp::send(&a.server, a.creds.as_ref(), &a.egress, msg)
                .await
                .map_err(|e| failure(&e))
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn messages_are_automatic_plain_text() {
        let from: Mailbox = "Bragnan <noreply@example.org>".parse().unwrap();
        let email = |to: &str| Email {
            to: to.into(),
            subject: "Reminder: call Mum".into(),
            text: "Due today.".into(),
        };
        let raw = String::from_utf8(message(&from, &email("ada@example.org")).unwrap().formatted()).unwrap();
        assert!(raw.contains("Auto-Submitted: auto-generated"));
        assert!(raw.contains("Subject: Reminder: call Mum"));
        assert!(matches!(
            message(&from, &email("not an address")),
            Err(SendError::Failed("invalid_address"))
        ));
    }

    #[test]
    fn a_refused_sign_in_is_not_tried_again() {
        assert_eq!(
            failure(&bragnan_mail::fail("auth_failed")),
            SendError::Failed("auth_failed")
        );
        assert_eq!(
            failure(&bragnan_mail::fail("unreachable")),
            SendError::Retry("unreachable")
        );
    }
}
