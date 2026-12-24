//! Ways out to the internet (ADR-0137): the address sites see is the one of a proxy or a VPN the person
//! chose, their home first of all, instead of the server's, which some sites refuse.
//!
//! - A way out belongs to the instance, and serves everyone, or to one member, and serves their requests
//!   only. A member's own comes first.
//! - It says what goes through it ([`Use`]) and when ([`Rule`]): always, for a list of sites, or once more
//!   when a site refuses the server's address.
//! - The egress guard decides before it, and nothing goes directly in place of one that fails
//!   (`bragnan_net::way_out`).
//! - Its password, its WireGuard file or its key are sealed with the envelope encryption, and never leave
//!   the server.

mod check;
mod refused;
mod store;

use serde::{Deserialize, Serialize};

pub use bragnan_tunnels::Device;
pub use bragnan_tunnels::client::{Closed, Tunnels};
pub use check::look;
pub use refused::{Refused, by_address};
pub use store::{Changes, New, Picked, Seen, WayOut, checked, create, delete, get, list, one, pick, update};

/// AAD purpose of the sealed secret (also listed for key rotation).
pub const SECRET_PURPOSE: &str = "way_out.secret";
/// Of one member, or of the instance.
pub const MAX_WAYS: i64 = 10;
/// Sites a rule names at most.
pub const MAX_SITES: usize = 100;
/// The largest WireGuard file or key.
pub const MAX_SECRET: usize = 8 * 1024;

macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $v:ident = $w:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($(#[$vdoc])* $v),+ }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$v),+];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$v => $w),+ }
            }

            pub fn parse(s: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|v| v.as_str() == s)
            }
        }
    };
}

words! {
    /// How the traffic goes out.
    #[schema(as = WayOutKind)]
    Kind {
        Http = "http",
        Socks5 = "socks5",
        /// A WireGuard file, of a home router or of a VPN service.
        Wireguard = "wireguard",
        /// A device at home, by Tailscale.
        Tailscale = "tailscale",
    }
}

words! {
    /// What can go through a way out.
    #[schema(as = WayOutUse)]
    Use {
        /// Pages and documents the assistant reads.
        Pages = "pages",
        /// The assistant's browser.
        Browser = "browser",
        Search = "search",
        /// APIs the person connected.
        Apis = "apis",
        /// Programs of the code sandbox that are allowed some network.
        Code = "code",
    }
}

words! {
    #[schema(as = WayOutRule)]
    Rule {
        Always = "always",
        /// Only for the sites it lists.
        Sites = "sites",
        /// Once more by it, when a site refuses the server's address.
        Refused = "refused",
    }
}

/// `https://www.Example.com/x`, `*.example.com` and `example.com` are all written `example.com`: a site and
/// what is under it. `None` when it is not a site on the internet.
pub fn site(raw: &str) -> Option<String> {
    let s = raw.trim().to_lowercase();
    let s = s.split_once("://").map_or(s.as_str(), |(_, rest)| rest);
    let s = s.split(['/', '?', '#', ':']).next().unwrap_or_default();
    let s = s.strip_prefix("*.").unwrap_or(s);
    let s = s.strip_prefix("www.").unwrap_or(s).trim_end_matches('.');
    let url = bragnan_net::validate_url(&format!("https://{s}/")).ok()?;
    let host = url.host_str()?;
    let labels = host.split('.').count();
    (labels >= 2 && host.parse::<std::net::IpAddr>().is_err()).then(|| host.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_is_written_as_people_write_it() {
        for raw in [
            "https://www.Leclercdrive.fr/magasin?x=1",
            "*.leclercdrive.fr",
            " leclercdrive.fr. ",
            "leclercdrive.fr:443",
        ] {
            assert_eq!(site(raw).as_deref(), Some("leclercdrive.fr"), "{raw}");
        }
        assert_eq!(site("bücher.example").as_deref(), Some("xn--bcher-kva.example"));
        for bad in ["", "localhost", "10.0.0.1", "a b.example", "u@x.example/"] {
            assert_eq!(site(bad), None, "{bad}");
        }
    }

    #[test]
    fn words_are_those_of_the_database() {
        let sql = include_str!("../../db/migrations/20270413000001_ways_out.sql");
        for w in Kind::ALL
            .iter()
            .map(|k| k.as_str())
            .chain(Use::ALL.iter().map(|k| k.as_str()))
            .chain(Rule::ALL.iter().map(|k| k.as_str()))
        {
            assert!(sql.contains(&format!("'{w}'")), "{w}");
        }
        assert_eq!(Kind::parse("wireguard"), Some(Kind::Wireguard));
        assert_eq!(Use::parse("mail"), None);
    }
}
