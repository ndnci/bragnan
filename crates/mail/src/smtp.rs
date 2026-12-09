//! SMTP: sending through the account's server, connected to an address the egress guard checked.

use bragnan_core::error::Error;
use lettre::transport::smtp::authentication::{Credentials as SmtpCredentials, Mechanism};
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::{Credentials, Security, Server, Settings, TIMEOUT, fail};

async fn transport(
    server: &Server,
    creds: &Credentials,
    settings: &Settings,
) -> Result<AsyncSmtpTransport<Tokio1Executor>, Error> {
    let addrs = crate::resolve(server, settings).await?;
    // lettre resolves the name it is given: give it the checked address, and the real host name
    // for TLS so the certificate is still verified against it.
    let ip = addrs.first().ok_or_else(|| fail("unreachable"))?.ip();
    let tls = match server.security {
        Security::None => Tls::None,
        s => {
            let params = TlsParameters::new(server.host.trim_matches(['[', ']']).to_owned())
                .map_err(|_| fail("tls"))?;
            if s == Security::Tls {
                Tls::Wrapper(params)
            } else {
                Tls::Required(params)
            }
        }
    };
    Ok(
        AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(ip.to_string())
            .port(server.port)
            .tls(tls)
            .timeout(Some(TIMEOUT))
            .credentials(SmtpCredentials::new(
                creds.username.clone(),
                creds.password.as_str().to_owned(),
            ))
            .authentication(if creds.xoauth2 {
                vec![Mechanism::Xoauth2]
            } else {
                vec![Mechanism::Plain, Mechanism::Login]
            })
            .build(),
    )
}

fn classify(e: &lettre::transport::smtp::Error) -> Error {
    if e.is_permanent() && e.status().is_some_and(|c| c.to_string().starts_with("53")) {
        fail("auth_failed")
    } else if e.is_tls() {
        fail("tls")
    } else if e.is_permanent() || e.is_transient() {
        fail("protocol")
    } else {
        fail("unreachable")
    }
}

/// Checks that the server answers and accepts the sign-in.
pub async fn test(server: &Server, creds: &Credentials, settings: &Settings) -> Result<(), Error> {
    let t = transport(server, creds, settings).await?;
    match t.test_connection().await {
        Ok(true) => Ok(()),
        Ok(false) => Err(fail("unreachable")),
        Err(e) => Err(classify(&e)),
    }
}

/// Sends a message; returns the server's acceptance line (no content).
pub async fn send(
    server: &Server,
    creds: &Credentials,
    settings: &Settings,
    message: Message,
) -> Result<(), Error> {
    let t = transport(server, creds, settings).await?;
    t.send(message).await.map(|_| ()).map_err(|e| classify(&e))
}
