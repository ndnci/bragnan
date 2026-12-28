//! A mailbox reached by a way out (ADR-0137): both servers are asked of it, by the address the guard checked, and
//! nothing goes directly when it lets nothing through.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bragnan_core::error::Error;
use bragnan_mail::{Credentials, Security, Server, Settings, imap, smtp};
use bragnan_net::Policy;
use bragnan_net::way_out::{Failure, Kind, Out, Sites, WayOut};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use zeroize::Zeroizing;

/// An address of the internet, which these tests never reach: the one of `bragnan-net`.
fn server(port: u16) -> Server {
    Server {
        host: "93.184.216.34".into(),
        port,
        security: Security::StartTls,
    }
}

fn creds() -> Credentials {
    Credentials {
        username: "ada".into(),
        password: Zeroizing::new("a-password".into()),
        xoauth2: false,
    }
}

fn by(out: Out) -> Settings {
    Settings {
        out: Some(out),
        ..Settings::default()
    }
}

fn code(e: Error) -> String {
    e.fields[0].code.clone()
}

/// A proxy that lets one connection through, to a server that says `hello`, and gives back what it was asked and
/// the first words said to the server.
async fn proxy(hello: &'static str) -> (Out, tokio::task::JoinHandle<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut asked = Vec::new();
        while !asked.ends_with(b"\r\n\r\n") {
            asked.push(s.read_u8().await.unwrap());
        }
        s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
        s.write_all(hello.as_bytes()).await.unwrap();
        let mut said = vec![0u8; 256];
        let n = s.read(&mut said).await.unwrap();
        let first = String::from_utf8_lossy(&asked).lines().next().unwrap().to_owned();
        (first, String::from_utf8_lossy(&said[..n]).into_owned())
    });
    let way = WayOut::new(Kind::Http, "127.0.0.1", port, None, Policy::AllowPrivate).unwrap();
    (Out::new(way, Sites::All), seen)
}

#[tokio::test]
async fn both_servers_are_reached_by_it() {
    let (out, seen) = proxy("* OK ready\r\n").await;
    assert!(imap::test(&server(143), &creds(), &by(out)).await.is_err());
    let (asked, said) = seen.await.unwrap();
    assert_eq!(asked, "CONNECT 93.184.216.34:143 HTTP/1.1");
    assert!(said.contains("STARTTLS"), "{said}");

    let (out, seen) = proxy("220 mail.example ready\r\n").await;
    assert!(smtp::test(&server(587), &creds(), &by(out)).await.is_err());
    let (asked, said) = seen.await.unwrap();
    assert_eq!(asked, "CONNECT 93.184.216.34:587 HTTP/1.1");
    assert!(said.starts_with("EHLO"), "{said}");
}

#[tokio::test]
async fn nothing_goes_directly_when_it_lets_nothing_through() {
    let closed = || by(Out::closed(Failure::DeviceOff, Sites::All));
    let e = imap::test(&server(143), &creds(), &closed()).await.err().unwrap();
    assert_eq!(code(e), "way_out");
    let e = smtp::test(&server(587), &creds(), &closed()).await.err().unwrap();
    assert_eq!(code(e), "way_out");
}

#[tokio::test]
async fn a_server_of_ones_own_network_is_reached_from_here() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let settings = Settings {
        private_hosts: vec![format!("127.0.0.1:{port}")],
        ..by(Out::closed(Failure::DeviceOff, Sites::All))
    };
    let here = Server {
        host: "127.0.0.1".into(),
        port,
        security: Security::None,
    };
    let creds = creds();
    let (_, came) = tokio::join!(smtp::test(&here, &creds, &settings), async {
        let (mut s, _) = listener.accept().await.unwrap();
        s.write_all(b"554 no\r\n").await.unwrap();
    });
    assert_eq!(came, ());
}
