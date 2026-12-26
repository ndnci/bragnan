//! The players an answer can open where it is read (ADR-0180): `contracts/media-players.json`, which the clients
//! read too. The server only says which addresses the page may show in a frame.

use std::sync::LazyLock;

use serde::Deserialize;

/// The feature that turns them on (ADR-0157).
pub const FEATURE: &str = "outside_media";
const SITE: &str = "{site}";

#[derive(Debug, Deserialize)]
struct Player {
    origin: String,
    /// It runs on many servers: those an administrator named.
    #[serde(default)]
    sites: bool,
}

#[derive(Deserialize)]
struct Contract {
    players: Vec<Player>,
}

static PLAYERS: LazyLock<Vec<Player>> = LazyLock::new(|| {
    serde_json::from_str::<Contract>(include_str!("../../../contracts/media-players.json"))
        .map(|c| c.players)
        .unwrap_or_default()
});

/// Every address a frame may show, and nothing else; `sites` are names of servers (`hostname::normalize`).
pub fn origins(sites: &[String]) -> Vec<String> {
    PLAYERS
        .iter()
        .flat_map(|p| match p.sites {
            true => sites.iter().map(|s| p.origin.replace(SITE, s)).collect(),
            false => vec![p.origin.clone()],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_shows_the_platforms_and_the_servers_that_were_named() {
        let alone = origins(&[]);
        assert_eq!(alone.len(), 5);
        assert!(alone.contains(&"https://www.youtube-nocookie.com".to_owned()));
        for origin in &alone {
            let name = origin.strip_prefix("https://").unwrap_or_default();
            assert!(crate::hostname::is_normalized(name), "{origin}");
        }
        let with = origins(&["video.example".to_owned()]);
        assert_eq!(with.len(), 6);
        assert!(with.contains(&"https://video.example".to_owned()));
    }
}
