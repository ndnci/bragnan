//! A search by a way out (ADR-0137). The search engine of this server is a program of its own, which goes out by itself
//! and does not know for whom it searches. For the time of one search, it is given a proxy that leads to the way out
//! of the person who asks: `deploy/compose/compose.yml` writes, for each port, the same engines a second time, off
//! unless they are named, that go out by this port.
//!
//! One search at a time by port: when it ends, the port closes with every connection made through it, so that
//! nothing of one person goes out by the way of another.

use std::net::Ipv4Addr;
use std::sync::Arc;

use bragnan_core::redact::Secret;
use bragnan_net::proxy::{Rules, Service, serve_by};
use bragnan_net::way_out::{Out, basic};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, MutexGuard};
use tokio::task::JoinHandle;

/// The ports the search engine knows, and so how many searches go out at once.
pub const PORTS: [u16; 3] = [8181, 8182, 8183];
/// The engines that go out this way, by their name in SearXNG. From a home, more of them answer than from a server.
pub const ENGINES: [&str; 5] = ["duckduckgo", "bing", "yahoo", "brave", "mwmbl"];
/// The name it signs in with.
pub const USER: &str = "bragnan";

static TURNS: [Mutex<()>; PORTS.len()] = [const { Mutex::const_new(()) }; PORTS.len()];

/// Open until it is dropped.
pub struct Relay {
    /// What to ask SearXNG: the engines that go out by this port.
    pub engines: String,
    serving: JoinHandle<()>,
    _turn: MutexGuard<'static, ()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

/// The first port that is free, or that becomes so.
async fn turn() -> (usize, MutexGuard<'static, ()>) {
    for (i, t) in TURNS.iter().enumerate() {
        if let Ok(turn) = t.try_lock() {
            return (i, turn);
        }
    }
    let waits = TURNS.iter().map(|t| Box::pin(t.lock()));
    let (turn, i, _) = futures_util::future::select_all(waits).await;
    (i, turn)
}

/// Opens a port at `at` for one search by `out`; `secret` is shared with the search engine alone.
pub async fn open(at: Ipv4Addr, out: &Out, secret: &Secret<String>) -> std::io::Result<Relay> {
    let (i, turn) = turn().await;
    let listener = TcpListener::bind((at, PORTS[i])).await?;
    let service = Service {
        rules: Arc::new(Rules::public()),
        out: Some(Arc::new(out.clone())),
        login: Some(basic(USER, secret.expose())),
        log: None,
    };
    Ok(Relay {
        engines: ENGINES.map(|e| format!("{e} away {}", i + 1)).join(","),
        serving: tokio::spawn(serve_by(listener, service)),
        _turn: turn,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The names and the ports are written in the compose file too.
    #[test]
    fn the_search_engine_is_told_the_same() {
        let compose = include_str!("../../../../deploy/compose/compose.yml");
        let line = |start: &str| {
            compose
                .lines()
                .map(str::trim)
                .find_map(|l| Some(l.split_once(start)?.1.split_once("; do")?.0))
                .unwrap()
                .to_owned()
        };
        assert_eq!(line("for engine in "), "yahoo bing mwmbl");
        assert_eq!(line("for away in "), "1 2 3");
        assert_eq!(line("for by in "), ENGINES.join(" "));
        assert!(compose.contains(&format!("http://{USER}:$$SEARXNG_SECRET@worker:818$$away")));
        assert_eq!(PORTS.map(|p| p - 8180), [1, 2, 3]);
    }
}
