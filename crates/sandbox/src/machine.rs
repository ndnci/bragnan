//! A controller that serves an instance from another machine (ADR-0209): over TLS only, with a certificate of its
//! own that the instance believes and no other, to whoever has its token. Both are in the code this machine makes.

use std::io;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::serve::Listener;
use bragnan_core::redact::Secret;
use bragnan_core::sandbox_machines::Machine;
use rcgen::{CertificateParams, DnType, KeyPair};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc};
use tokio_rustls::server::TlsStream;
use tokio_rustls::{TlsAcceptor, rustls};
use zeroize::Zeroizing;

/// Where it listens when the address says no port.
pub const PORT: u16 = 8443;
/// Somebody who opens a connection and says nothing does not hold a place for longer.
const HANDSHAKE: Duration = Duration::from_secs(10);
/// Connections being encrypted at a time: strangers that open many wait for each other, not the instance's.
const HANDSHAKES: usize = 64;
/// The code is replaced long before.
const YEARS: i64 = 20;

/// The files that say who this machine is: `token`, `certificate.der` and `key.der`.
pub struct Identity {
    pub token: Zeroizing<String>,
    pub certificate: Vec<u8>,
    key: Zeroizing<Vec<u8>>,
}

/// An address as it was given, `host` or `host:port`, with its port.
pub fn address(given: &str) -> Option<(String, u16)> {
    let url = bragnan_net::Url::parse(&format!("https://{}", given.trim())).ok()?;
    let alone = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
    let named = url.username().is_empty() && url.password().is_none();
    let port = if given.trim().ends_with(":443") {
        443
    } else {
        url.port().unwrap_or(PORT)
    };
    (alone && named).then(|| Some((url.host_str()?.to_owned(), port)))?
}

/// Writes a file that only this user reads.
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let new = path.with_extension("new");
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&new)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    std::fs::rename(&new, path)
}

impl Identity {
    fn files(dir: &Path) -> [PathBuf; 3] {
        ["token", "certificate.der", "key.der"].map(|f| dir.join(f))
    }

    pub fn read(dir: &Path) -> io::Result<Self> {
        let [token, certificate, key] = Self::files(dir);
        Ok(Self {
            token: Zeroizing::new(std::fs::read_to_string(token)?.trim().to_owned()),
            certificate: std::fs::read(certificate)?,
            key: Zeroizing::new(std::fs::read(key)?),
        })
    }

    /// Makes a new one for this host: the codes made before open nothing any more.
    pub fn make(dir: &Path, host: &str) -> io::Result<Self> {
        let failed = |e: rcgen::Error| io::Error::other(e.to_string());
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let mut params = CertificateParams::new(vec![host.to_owned()]).map_err(failed)?;
        params
            .distinguished_name
            .push(DnType::CommonName, "Bragnan sandbox machine");
        let now = time::OffsetDateTime::now_utc();
        // The clocks of two machines are not the same.
        params.not_before = now - time::Duration::days(1);
        params.not_after = now + time::Duration::days(365 * YEARS);
        let key = KeyPair::generate().map_err(failed)?;
        let certificate = params.self_signed(&key).map_err(failed)?;
        let made = Self {
            token: Zeroizing::new(bragnan_core::token::issue("").plaintext.expose().clone()),
            certificate: certificate.der().to_vec(),
            key: Zeroizing::new(key.serialize_der()),
        };
        std::fs::create_dir_all(dir)?;
        let [token, certificate, key] = Self::files(dir);
        write(&token, made.token.as_bytes())?;
        write(&certificate, &made.certificate)?;
        write(&key, &made.key)?;
        Ok(made)
    }

    /// What the instance is given.
    pub fn code(&self, name: &str, host: &str, port: u16) -> Option<Secret<String>> {
        Machine::new(
            name,
            &format!("https://{host}:{port}"),
            Secret::new(self.token.to_string()),
            self.certificate.clone(),
        )
        .map(|m| m.code())
    }

    fn acceptor(&self) -> io::Result<TlsAcceptor> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let key = rustls::pki_types::PrivateKeyDer::try_from(self.key.to_vec()).map_err(io::Error::other)?;
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            // The only client is an instance of Bragnan.
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(vec![self.certificate.clone().into()], key)
            .map_err(io::Error::other)?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(TlsAcceptor::from(Arc::new(config)))
    }

    /// Listens on `bind`, over TLS.
    pub async fn listen(&self, bind: &str) -> io::Result<Encrypted> {
        let acceptor = self.acceptor()?;
        let listener = TcpListener::bind(bind).await?;
        let address = listener.local_addr()?;
        let (ready, taken) = mpsc::channel(HANDSHAKES);
        tokio::spawn(greet(listener, acceptor, ready));
        Ok(Encrypted { address, taken })
    }
}

/// Encrypts what comes in, each connection beside the others. It ends with the one that listens.
async fn greet(
    mut listener: TcpListener,
    acceptor: TlsAcceptor,
    ready: mpsc::Sender<(TlsStream<TcpStream>, SocketAddr)>,
) {
    let places = Arc::new(Semaphore::new(HANDSHAKES));
    loop {
        let (stream, from) = tokio::select! {
            () = ready.closed() => return,
            // Waits a little and tries again by itself when the system refuses.
            c = Listener::accept(&mut listener) => c,
        };
        let Ok(place) = places.clone().acquire_owned().await else {
            return;
        };
        let (acceptor, ready) = (acceptor.clone(), ready.clone());
        tokio::spawn(async move {
            let _place = place;
            match tokio::time::timeout(HANDSHAKE, acceptor.accept(stream)).await {
                Ok(Ok(stream)) => {
                    let _ = ready.send((stream, from)).await;
                }
                // Anybody can knock at a port: this is no trouble of this machine.
                Ok(Err(e)) => tracing::debug!(error = %e, "a connection was not encrypted"),
                Err(_) => tracing::debug!("a connection said nothing"),
            }
        });
    }
}

/// Connections once they are encrypted, for [`axum::serve`].
pub struct Encrypted {
    address: SocketAddr,
    taken: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
}

impl Listener for Encrypted {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.taken.recv().await {
            Some(c) => c,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.address)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn an_address_is_a_host_and_perhaps_a_port() {
        let of = |a| address(a).map(|(h, p)| format!("{h} {p}"));
        assert_eq!(of("203.0.113.7").as_deref(), Some("203.0.113.7 8443"));
        assert_eq!(
            of("big.example.com:9000").as_deref(),
            Some("big.example.com 9000")
        );
        assert_eq!(of("big.example.com:443").as_deref(), Some("big.example.com 443"));
        assert_eq!(of("[2001:db8::1]:9000").as_deref(), Some("[2001:db8::1] 9000"));
        for bad in ["", "a b", "https://a", "me@host", "host/path", "host?x"] {
            assert_eq!(of(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_identity_is_kept_and_only_its_user_reads_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("bragnan-machine-{}", uuid::Uuid::new_v4()));
        assert!(Identity::read(&dir).is_err());
        let made = Identity::make(&dir, "203.0.113.7").unwrap();
        let read = Identity::read(&dir).unwrap();
        assert_eq!(*made.token, *read.token);
        assert_eq!(made.certificate, read.certificate);
        for f in Identity::files(&dir) {
            assert_eq!(std::fs::metadata(f).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let code = read.code("Big one", "203.0.113.7", 8443).unwrap();
        assert_eq!(
            Machine::read(code.expose()).unwrap().url,
            "https://203.0.113.7:8443"
        );
        let again = Identity::make(&dir, "203.0.113.7").unwrap();
        assert!(*again.token != *read.token && again.certificate != read.certificate);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
