//! What a way out can be made from: `contracts/ways-out.json`, which the lists of the apps show too.

use std::sync::LazyLock;

use serde::Deserialize;

use crate::Kind;

#[derive(Deserialize)]
struct Service {
    id: String,
    kinds: Vec<Kind>,
}

#[derive(Deserialize)]
struct Contract {
    services: Vec<Service>,
}

static SERVICES: LazyLock<Vec<Service>> = LazyLock::new(|| {
    serde_json::from_str::<Contract>(include_str!("../../../contracts/ways-out.json"))
        .map(|c| c.services)
        .unwrap_or_default()
});

/// Whether this service is in the list, and gives this kind of way out.
pub fn gives(service: &str, kind: Kind) -> bool {
    SERVICES
        .iter()
        .any(|s| s.id == service && s.kinds.contains(&kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_read() {
        assert!(gives("home_tailscale", Kind::Tailscale));
        assert!(gives("own_proxy", Kind::Socks5));
        assert!(!gives("home_router", Kind::Http));
        assert!(!gives("elsewhere", Kind::Http));
        // Every kind can be chosen, and a name fits its column.
        for kind in Kind::ALL {
            assert!(SERVICES.iter().any(|s| s.kinds.contains(kind)), "{kind:?}");
        }
        assert!(SERVICES.iter().all(|s| (2..=40).contains(&s.id.len())));
    }
}
