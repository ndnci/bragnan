//! Email delivery over SMTP (instance configuration, see `BRAGNAN_SMTP_*`).
//!
//! STARTTLS is required when chosen (never opportunistic), certificates are verified, and the
//! password never leaves the transport. Messages are plain text and marked as automatic.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use bragnan_core::config::{SmtpConfig, SmtpSecurity};
use bragnan_core::error::{Error, ErrorKind};
use lettre::message::header::{ContentType, HeaderName, HeaderValue};
use lettre::message::{Mailbox, Message};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

/// An email to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
}

/// Why a send failed: worth retrying, or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendError {
    Retry(&'static str),
    Failed(&'static str),
}

pub type SendFuture<'a> = Pin<Box<dyn Future<Output = Result<(), SendError>> + Send + 'a>>;

/// Something that sends email: SMTP in production, a recorder in tests.
pub trait Mailer: Send + Sync {
    fn send<'a>(&'a self, email: &'a Email) -> SendFuture<'a>;
}

pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpMailer {
    pub fn new(cfg: &SmtpConfig) -> Result<Self, Error> {
        let invalid =
            |what: &str| Error::new(ErrorKind::Internal, format!("invalid SMTP configuration: {what}"));
        let from: Mailbox = cfg.from.parse().map_err(|_| invalid("BRAGNAN_SMTP_FROM"))?;
        let mut builder = match cfg.security {
            SmtpSecurity::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&cfg.host),
            SmtpSecurity::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&cfg.host),
            SmtpSecurity::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host)),
        }
        .map_err(|_| invalid("BRAGNAN_SMTP_HOST"))?
        .port(cfg.port)
        .timeout(Some(Duration::from_secs(20)));
        if let (Some(user), Some(pass)) = (&cfg.username, &cfg.password) {
            builder = builder.credentials(Credentials::new(user.clone(), pass.expose().clone()));
        }
        Ok(Self {
            transport: builder.build(),
            from,
        })
    }

    fn message(&self, email: &Email) -> Result<Message, SendError> {
        let to: Mailbox = email
            .to
            .parse()
            .map_err(|_| SendError::Failed("invalid_address"))?;
        let mut msg = Message::builder()
            .from(self.from.clone())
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
}

impl Mailer for SmtpMailer {
    fn send<'a>(&'a self, email: &'a Email) -> SendFuture<'a> {
        Box::pin(async move {
            let msg = self.message(email)?;
            match self.transport.send(msg).await {
                Ok(_) => Ok(()),
                // Permanent SMTP replies (5xx) will not succeed by retrying.
                Err(e) if e.is_permanent() => Err(SendError::Failed("rejected")),
                Err(_) => Err(SendError::Retry("smtp")),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use bragnan_core::redact::Secret;

    #[test]
    fn builds_messages_without_leaking_credentials() {
        let cfg = SmtpConfig {
            host: "smtp.example.org".into(),
            port: 587,
            security: SmtpSecurity::StartTls,
            username: Some("u".into()),
            password: Some(Secret::new("hunter2".into())),
            from: "Bragnan <noreply@example.org>".into(),
        };
        let m = SmtpMailer::new(&cfg).unwrap();
        let msg = m
            .message(&Email {
                to: "ada@example.org".into(),
                subject: "Reminder: call Mum".into(),
                text: "Due today.".into(),
            })
            .unwrap();
        let raw = String::from_utf8(msg.formatted()).unwrap();
        assert!(raw.contains("Auto-Submitted: auto-generated"));
        assert!(raw.contains("Subject: Reminder: call Mum"));
        assert!(!raw.contains("hunter2"));
        assert!(matches!(
            m.message(&Email {
                to: "not an address".into(),
                subject: "x".into(),
                text: "y".into()
            }),
            Err(SendError::Failed("invalid_address"))
        ));
    }
}
