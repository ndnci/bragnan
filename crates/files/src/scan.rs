//! Malware scanning with a ClamAV daemon (`clamd`, INSTREAM command), when one is configured.
//! Without one, files are marked `skipped` ("not scanned") — never reported as clean.
//!
//! The daemon is the one an administrator chose in the interface (`instance_settings.clamav_addr`,
//! empty for none), else the environment's (`BRAGNAN_CLAMAV_ADDR`).

use std::path::Path;
use std::time::Duration;

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use sqlx::PgPool;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// The daemon's address: the administrators' choice, else `initial` (the environment's).
pub async fn address(pool: &PgPool, initial: Option<&str>) -> Result<Option<String>, Error> {
    let chosen: Option<Option<String>> = sqlx::query_scalar("SELECT clamav_addr FROM instance_settings")
        .fetch_optional(pool)
        .await
        .map_err(db_err)?;
    Ok(pick(chosen.flatten(), initial))
}

fn pick(chosen: Option<String>, initial: Option<&str>) -> Option<String> {
    match chosen {
        Some(a) if a.trim().is_empty() || a == OFF => None,
        Some(a) => Some(a),
        None => initial.map(str::to_owned),
    }
}

/// What the administrators' choice is when they turned scanning off on purpose.
pub const OFF: &str = "off";

/// Whether new files are scanned, inside a request's transaction.
pub async fn enabled(tx: &mut Tx, initial: bool) -> Result<bool, Error> {
    let chosen: Option<Option<String>> = sqlx::query_scalar("SELECT clamav_addr FROM instance_settings")
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_err)?;
    Ok(pick(chosen.flatten(), initial.then_some("set")).is_some())
}

/// Checks an address an administrator typed (`host:port`) and that a ClamAV daemon answers there;
/// returns its version. Cloud metadata addresses are refused.
pub async fn probe(addr: &str) -> Result<String, Error> {
    let invalid = || Error::field("address", "invalid");
    let (host, port) = addr.trim().rsplit_once(':').ok_or_else(invalid)?;
    let port: u16 = port.parse().map_err(|_| invalid())?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || host.contains(['/', '@', ' ']) {
        return Err(invalid());
    }
    let unreachable = || Error::field("address", "unreachable");
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| unreachable())?
        .collect();
    if addrs.is_empty() {
        return Err(unreachable());
    }
    for a in &addrs {
        bragnan_net::check_ip(a.ip(), bragnan_net::Policy::AllowPrivate)
            .map_err(|_| Error::field("address", "forbidden"))?;
    }
    let ask = async {
        let mut s = TcpStream::connect(&addrs[..]).await.ok()?;
        s.write_all(b"zVERSION\0").await.ok()?;
        let mut reply = Vec::new();
        s.read_to_end(&mut reply).await.ok()?;
        let text = String::from_utf8_lossy(&reply)
            .trim_end_matches(['\0', '\n'])
            .to_owned();
        text.starts_with("ClamAV ").then_some(text)
    };
    tokio::time::timeout(Duration::from_secs(5), ask)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| Error::field("address", "not_clamav"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    /// The signature name reported by ClamAV.
    Infected(String),
}

#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    #[error("scanner unavailable: {0}")]
    Unavailable(String),
    #[error("unexpected scanner reply")]
    Protocol,
}

const CHUNK: usize = 64 * 1024;

/// Streams `path` to clamd at `addr` (`host:port`) and returns its verdict. The name is resolved
/// and checked again at each scan, so that it cannot later point at a cloud metadata address.
pub async fn clamd(addr: &str, path: &Path) -> Result<Verdict, ScanError> {
    let io = |e: std::io::Error| ScanError::Unavailable(e.to_string());
    let run = async {
        let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host(addr).await.map_err(io)?.collect();
        if addrs.is_empty()
            || addrs
                .iter()
                .any(|a| bragnan_net::check_ip(a.ip(), bragnan_net::Policy::AllowPrivate).is_err())
        {
            return Err(ScanError::Unavailable("the address is not allowed".into()));
        }
        let mut stream = TcpStream::connect(&addrs[..]).await.map_err(io)?;
        let mut file = tokio::fs::File::open(path).await.map_err(io)?;
        stream.write_all(b"zINSTREAM\0").await.map_err(io)?;
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = file.read(&mut buf).await.map_err(io)?;
            if n == 0 {
                break;
            }
            stream.write_all(&(n as u32).to_be_bytes()).await.map_err(io)?;
            stream.write_all(&buf[..n]).await.map_err(io)?;
        }
        stream.write_all(&0u32.to_be_bytes()).await.map_err(io)?;
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).await.map_err(io)?;
        parse(&reply)
    };
    tokio::time::timeout(Duration::from_secs(300), run)
        .await
        .map_err(|_| ScanError::Unavailable("timeout".into()))?
}

/// Whether clamd answers, without giving it anything to read.
pub async fn alive(addr: &str) -> bool {
    let ask = async {
        let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host(addr).await.ok()?.collect();
        if addrs.is_empty()
            || addrs
                .iter()
                .any(|a| bragnan_net::check_ip(a.ip(), bragnan_net::Policy::AllowPrivate).is_err())
        {
            return None;
        }
        let mut stream = TcpStream::connect(&addrs[..]).await.ok()?;
        stream.write_all(b"zPING\0").await.ok()?;
        let mut reply = [0u8; 4];
        stream.read_exact(&mut reply).await.ok()?;
        Some(&reply == b"PONG")
    };
    matches!(
        tokio::time::timeout(Duration::from_secs(5), ask).await,
        Ok(Some(true))
    )
}

fn parse(reply: &[u8]) -> Result<Verdict, ScanError> {
    let text = String::from_utf8_lossy(reply);
    let text = text.trim_end_matches(['\0', '\n']).trim();
    let body = text
        .strip_prefix("stream:")
        .map(str::trim)
        .ok_or(ScanError::Protocol)?;
    if body == "OK" {
        return Ok(Verdict::Clean);
    }
    if let Some(sig) = body.strip_suffix("FOUND") {
        let sig: String = sig.trim().chars().take(120).collect();
        return Ok(Verdict::Infected(sig));
    }
    if body.ends_with("ERROR") {
        return Err(ScanError::Unavailable(body.chars().take(120).collect()));
    }
    Err(ScanError::Protocol)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_scan_never_reaches_a_metadata_address() {
        let file = std::env::temp_dir().join(format!("bragnan-scan-{}", std::process::id()));
        std::fs::write(&file, b"x").unwrap_or_else(|e| panic!("{e}"));
        let verdict = clamd("169.254.169.254:3310", &file).await;
        let _ = std::fs::remove_file(&file);
        assert!(
            matches!(&verdict, Err(ScanError::Unavailable(m)) if m.contains("not allowed")),
            "{verdict:?}"
        );
    }

    #[test]
    fn the_administrators_choice_comes_before_the_environment() {
        assert_eq!(pick(None, Some("env:3310")).as_deref(), Some("env:3310"));
        assert_eq!(
            pick(Some("ui:3310".into()), Some("env:3310")).as_deref(),
            Some("ui:3310")
        );
        assert_eq!(pick(Some(OFF.into()), Some("env:3310")), None);
        assert_eq!(pick(None, None), None);
    }

    #[test]
    fn replies() {
        assert_eq!(parse(b"stream: OK\0").unwrap(), Verdict::Clean);
        assert_eq!(
            parse(b"stream: Win.Test.EICAR_HDB-1 FOUND\0").unwrap(),
            Verdict::Infected("Win.Test.EICAR_HDB-1".into())
        );
        assert!(matches!(
            parse(b"INSTREAM size limit exceeded. ERROR\0"),
            Err(ScanError::Protocol)
        ));
        assert!(matches!(
            parse(b"stream: Can't allocate memory ERROR\0"),
            Err(ScanError::Unavailable(_))
        ));
    }
}
