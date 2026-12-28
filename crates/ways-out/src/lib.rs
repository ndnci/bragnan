//! Ways out to the internet (ADR-0137): the address sites see is the one of a proxy or a VPN the person
//! chose, their home first of all, instead of the server's, which some sites refuse.
//!
//! - A way out belongs to the instance, and serves everyone, or to one member, and serves their requests
//!   only. A member's own comes first.
//! - It says what goes through it ([`Use`]) and when ([`Rule`]): always, for a list of sites, or once more
//!   when a site refuses the server's address.
//! - Each use can have a rule of its own.
//! - The egress guard decides before it, and nothing goes directly in place of one that fails, unless the person
//!   chose it ([`OnFailure`], `bragnan_net::way_out`).
//! - Its password, its WireGuard file or its key are sealed with the envelope encryption, and never leave
//!   the server.

mod check;
mod refused;
mod services;
mod store;

use serde::{Deserialize, Serialize};

pub use bragnan_tunnels::Device;
pub use bragnan_tunnels::client::{Closed, Tunnels};
pub use check::look;
pub use refused::{Refused, by_address};
pub use store::{
    Changes, New, OwnRules, Picked, Seen, WayOut, checked, create, delete, get, list, one, pick, set_tunnels,
    update,
};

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
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
        $(#[$doc])*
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
        /// Searches on the web and of scientific papers.
        Searches = "searches",
        /// APIs the person connected.
        Apis = "apis",
        /// Programs of the code sandbox that are allowed some network.
        Code = "code",
        /// Mail servers and the calls of mail services.
        Mail = "mail",
        /// Calendars and contacts.
        Calendars = "calendars",
        /// Models of a service on the internet; never those of the person's own network.
        Models = "models",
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

words! {
    /// What becomes of a request when the way out lets nothing through.
    #[schema(as = WayOutOnFailure)]
    OnFailure {
        /// It fails and says why.
        Stop = "stop",
        /// It goes out by the server, which the site then sees.
        Server = "server",
    }
}

impl Use {
    /// Whether what goes out this way learns that a site refused the server's address, and can be sent once more.
    /// Of the others, a program goes out by the server with [`Rule::Refused`], as nothing tells it apart; mail,
    /// calendars and models, chosen one by one, always take the way out.
    pub fn tells(self) -> bool {
        matches!(self, Use::Pages | Use::Browser | Use::Searches | Use::Apis)
    }

    /// The rule it follows, from the one of the way out and its own.
    pub fn rule(self, of_all: Rule, own: Option<Rule>) -> Rule {
        match own.unwrap_or(of_all) {
            Rule::Refused if !self.tells() && self != Use::Code => Rule::Always,
            rule => rule,
        }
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
            "https://www.Example.fr/magasin?x=1",
            "*.example.fr",
            " example.fr. ",
            "example.fr:443",
        ] {
            assert_eq!(site(raw).as_deref(), Some("example.fr"), "{raw}");
        }
        assert_eq!(site("bücher.example").as_deref(), Some("xn--bcher-kva.example"));
        for bad in ["", "localhost", "10.0.0.1", "a b.example", "u@x.example/"] {
            assert_eq!(site(bad), None, "{bad}");
        }
    }

    #[test]
    fn words_are_those_of_the_database() {
        let sql = [
            include_str!("../../db/migrations/20270413000001_ways_out.sql"),
            include_str!("../../db/migrations/20270705000002_ways_out_for_everything.sql"),
        ]
        .concat();
        for w in Kind::ALL
            .iter()
            .map(|k| k.as_str())
            .chain(Use::ALL.iter().map(|k| k.as_str()))
            .chain(Rule::ALL.iter().map(|k| k.as_str()))
            .chain(OnFailure::ALL.iter().map(|k| k.as_str()))
        {
            assert!(sql.contains(&format!("'{w}'")), "{w}");
        }
        assert_eq!(Kind::parse("wireguard"), Some(Kind::Wireguard));
        assert_eq!(Use::parse("files"), None);
    }

    #[test]
    fn what_cannot_tell_a_refusal_takes_the_way_out_once_chosen() {
        assert_eq!(Use::Pages.rule(Rule::Refused, None), Rule::Refused);
        assert_eq!(Use::Pages.rule(Rule::Refused, Some(Rule::Always)), Rule::Always);
        assert_eq!(Use::Models.rule(Rule::Refused, None), Rule::Always);
        assert_eq!(Use::Models.rule(Rule::Always, Some(Rule::Sites)), Rule::Sites);
        // Programs went out by the server with this rule before the others could be chosen.
        assert_eq!(Use::Code.rule(Rule::Refused, None), Rule::Refused);
    }
}
