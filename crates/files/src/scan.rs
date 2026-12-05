//! Malware scanning with a ClamAV daemon (`clamd`, INSTREAM command), when one is configured.
//! Without one, files are marked `skipped` ("not scanned") — never reported as clean.

use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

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

/// Streams `path` to clamd at `addr` (`host:port`) and returns its verdict.
pub async fn clamd(addr: &str, path: &Path) -> Result<Verdict, ScanError> {
    let io = |e: std::io::Error| ScanError::Unavailable(e.to_string());
    let run = async {
        let mut stream = TcpStream::connect(addr).await.map_err(io)?;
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
