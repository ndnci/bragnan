//! Which proxies in front of Bragnan are believed when they say who a request comes from.
//!
//! Each proxy adds the address it was called from at the end of `X-Forwarded-For`. Reading from the
//! end, the addresses of proxies one trusts are passed over; the first other one is the visitor's.
//! What a visitor writes in that header is further left, and never reached.

use std::fmt;
use std::net::{IpAddr, Ipv6Addr};
use std::str::FromStr;

/// Cloudflare's servers (<https://www.cloudflare.com/ips/>), also in `deploy/install/install.sh`.
pub const CLOUDFLARE: &[&str] = &[
    "173.245.48.0/20",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "141.101.64.0/18",
    "108.162.192.0/18",
    "190.93.240.0/20",
    "188.114.96.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
    "162.158.0.0/15",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "172.64.0.0/13",
    "131.0.72.0/22",
    "2400:cb00::/32",
    "2606:4700::/32",
    "2803:f800::/32",
    "2405:b500::/32",
    "2405:8100::/32",
    "2a06:98c0::/29",
    "2c0f:f248::/32",
];

/// An address, or all those that start alike (`203.0.113.0/24`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Network {
    first: IpAddr,
    prefix: u8,
}

impl Network {
    pub fn contains(&self, ip: IpAddr) -> bool {
        fn alike(a: &[u8], b: &[u8], bits: u8) -> bool {
            let (whole, rest) = (usize::from(bits / 8), bits % 8);
            a[..whole] == b[..whole] && (rest == 0 || (a[whole] ^ b[whole]) >> (8 - rest) == 0)
        }
        match (self.first, ip) {
            (IpAddr::V4(a), IpAddr::V4(b)) => alike(&a.octets(), &b.octets(), self.prefix),
            (IpAddr::V6(a), IpAddr::V6(b)) => alike(&a.octets(), &b.octets(), self.prefix),
            _ => false,
        }
    }
}

impl FromStr for Network {
    type Err = ();

    /// Under 8 bits, a network is a good part of the internet: nobody owns that many proxies.
    fn from_str(s: &str) -> Result<Self, ()> {
        let (first, prefix) = match s.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (s, None),
        };
        let first: IpAddr = first.parse().map_err(|_| ())?;
        let most = if first.is_ipv4() { 32 } else { 128 };
        let prefix: u8 = prefix.map_or(Ok(most), str::parse).map_err(|_| ())?;
        (8..=most)
            .contains(&prefix)
            .then_some(Self { first, prefix })
            .ok_or(())
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.first, self.prefix)
    }
}

/// The proxies an instance believes, besides those on its own private network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedProxies {
    pub cloudflare: bool,
    pub networks: Vec<Network>,
}

impl Default for TrustedProxies {
    fn default() -> Self {
        Self {
            cloudflare: true,
            networks: Vec::new(),
        }
    }
}

impl TrustedProxies {
    fn trusts(&self, ip: IpAddr) -> bool {
        let local = match ip {
            IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
        };
        local
            || self.networks.iter().any(|n| n.contains(ip))
            || self.cloudflare
                && CLOUDFLARE
                    .iter()
                    .filter_map(|n| n.parse::<Network>().ok())
                    .any(|n| n.contains(ip))
    }

    /// The visitor's address in an `X-Forwarded-For` chain. When every address is a proxy's (a LAN
    /// deployment), the first one.
    pub fn client(&self, forwarded_for: &str) -> Option<IpAddr> {
        let chain: Vec<IpAddr> = forwarded_for
            .split(',')
            .filter_map(|s| s.trim().parse().ok())
            .map(|ip| match ip {
                // An IPv4 address seen by a server that listens on IPv6.
                IpAddr::V6(v6) => unmapped(v6),
                v4 => v4,
            })
            .collect();
        chain
            .iter()
            .rev()
            .find(|ip| !self.trusts(**ip))
            .or_else(|| chain.first())
            .copied()
    }
}

fn unmapped(ip: Ipv6Addr) -> IpAddr {
    ip.to_ipv4_mapped().map_or(IpAddr::V6(ip), IpAddr::V4)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn client(trusted: &TrustedProxies, chain: &str) -> Option<String> {
        trusted.client(chain).map(|ip| ip.to_string())
    }

    #[test]
    fn forged_entries_are_ignored() {
        let t = TrustedProxies::default();
        for (chain, visitor) in [
            // A visitor sent their own header; the proxy added the real address.
            ("1.2.3.4, 203.0.113.9", Some("203.0.113.9")),
            // Two proxies on the private network: the public address before them.
            ("6.6.6.6, 203.0.113.9, 172.18.0.3", Some("203.0.113.9")),
            ("2001:db8::1, fd00::2", Some("2001:db8::1")),
            ("::ffff:203.0.113.9, 10.0.0.2", Some("203.0.113.9")),
            // Everyone on the LAN.
            ("192.168.1.5, 172.18.0.3", Some("192.168.1.5")),
            ("garbage, , nope", None),
        ] {
            assert_eq!(client(&t, chain).as_deref(), visitor, "{chain}");
        }
    }

    #[test]
    fn cloudflare_says_who_visits_unless_it_is_not_believed() {
        let chain = "1.2.3.4, 203.0.113.9, 172.69.1.2, 172.18.0.3";
        let mut t = TrustedProxies::default();
        assert_eq!(client(&t, chain).as_deref(), Some("203.0.113.9"));
        assert_eq!(
            client(&t, "2001:db8::7, 2a06:98c7::1, 10.0.0.1").as_deref(),
            Some("2001:db8::7")
        );
        t.cloudflare = false;
        assert_eq!(client(&t, chain).as_deref(), Some("172.69.1.2"));
    }

    #[test]
    fn a_proxy_of_ones_own_is_passed_over() {
        let t = TrustedProxies {
            cloudflare: false,
            networks: vec!["198.51.100.16/28".parse().unwrap()],
        };
        assert_eq!(
            client(&t, "203.0.113.9, 198.51.100.20").as_deref(),
            Some("203.0.113.9")
        );
        assert_eq!(
            client(&t, "203.0.113.9, 198.51.100.32").as_deref(),
            Some("198.51.100.32")
        );
    }

    #[test]
    fn networks_are_read_and_checked() {
        assert!(CLOUDFLARE.iter().all(|n| n.parse::<Network>().is_ok()));
        assert_eq!(
            "203.0.113.9".parse::<Network>().unwrap().to_string(),
            "203.0.113.9/32"
        );
        for bad in [
            "",
            "0.0.0.0/0",
            "::/0",
            "10.0.0.0/33",
            "proxy.example.org",
            "1.2.3.4/x",
        ] {
            assert!(bad.parse::<Network>().is_err(), "{bad}");
        }
    }
}
