//! SMTP: sending through the account's server, connected to an address the egress guard checked.

use std::net::{Ipv4Addr, SocketAddr};

use bragnan_core::error::Error;
use lettre::transport::smtp::authentication::{Credentials as SmtpCredentials, Mechanism};
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use tokio::net::{TcpListener, TcpStream};

use crate::{Credentials, Security, Server, Settings, TIMEOUT, fail};

/// lettre opens its connections itself: it is given an address of this process, which leads to the one already
/// opened by the way out. For one connection, as each transport sends one message.
async fn relay(mut server: TcpStream) -> Result<SocketAddr, Error> {
    let lost = |_| fail("unreachable");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.map_err(lost)?;
    let at = listener.local_addr().map_err(lost)?;
    tokio::spawn(tokio::time::timeout(TIMEOUT * 10, async move {
        if let Ok((mut client, _)) = listener.accept().await {
            drop(listener);
            let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
        }
    }));
    Ok(at)
}

async fn transport(
    server: &Server,
    creds: Option<&Credentials>,
    settings: &Settings,
) -> Result<AsyncSmtpTransport<Tokio1Executor>, Error> {
    let addrs = crate::resolve(server, settings).await?;
    // lettre resolves the name it is given: give it the checked address, and the real host name
    // for TLS so the certificate is still verified against it.
    let at = if crate::way_out(server, settings).is_some() {
        relay(crate::connect(server, &addrs, settings).await?).await?
    } else {
        *addrs.first().ok_or_else(|| fail("unreachable"))?
    };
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
    let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(at.ip().to_string())
        .port(at.port())
        .tls(tls)
        .timeout(Some(TIMEOUT));
    if let Some(creds) = creds {
        builder = builder
            .credentials(SmtpCredentials::new(
                creds.username.clone(),
                creds.password.as_str().to_owned(),
            ))
            .authentication(if creds.xoauth2 {
                vec![Mechanism::Xoauth2]
            } else {
                vec![Mechanism::Plain, Mechanism::Login]
            });
    }
    Ok(builder.build())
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

/// Checks that the server answers and accepts the sign-in (none with `None`: a relay that asks for
/// no user name).
pub async fn test<'a>(
    server: &Server,
    creds: impl Into<Option<&'a Credentials>>,
    settings: &Settings,
) -> Result<(), Error> {
    let t = transport(server, creds.into(), settings).await?;
    match t.test_connection().await {
        Ok(true) => Ok(()),
        Ok(false) => Err(fail("unreachable")),
        Err(e) => Err(classify(&e)),
    }
}

/// Sends a message. A server that takes the sign-in but not the message answers `rejected`.
pub async fn send<'a>(
    server: &Server,
    creds: impl Into<Option<&'a Credentials>>,
    settings: &Settings,
    message: Message,
) -> Result<(), Error> {
    let t = transport(server, creds.into(), settings).await?;
    t.send(message).await.map(|_| ()).map_err(|e| {
        let error = classify(&e);
        if e.is_permanent() && error.fields.iter().any(|f| f.code == "protocol") {
            fail("rejected")
        } else {
            error
        }
    })
}
