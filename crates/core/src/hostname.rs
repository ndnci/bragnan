// An internationalized sample name and its punycode, on purpose. cspell:ignore bücher bcher
//! Host names an administrator gives the instance (ADR-0075): one form for everything that stores,
//! compares or passes one on (the database, Caddy, the manager, a platform's API).
//!
//! The form is lower-case ASCII, internationalized names in punycode (`bücher.example` becomes
//! `xn--bcher-kva.example`), without the final dot. IP addresses, wildcards, ports, paths and
//! single labels are refused.

/// Why a name is refused, as a stable code for the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Empty, or not a name at all (spaces, a path, a port, characters a name cannot hold).
    Invalid,
    /// An IP address: a domain is needed for a certificate and for people to type.
    Ip,
    /// `*.example.com`: every name has to be added, and proved, on its own.
    Wildcard,
    /// More than 253 characters, or a part of more than 63.
    TooLong,
    /// One part only (`localhost`, `intranet`): not a name of the public DNS.
    NotPublic,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Ip => "ip_address",
            Self::Wildcard => "wildcard",
            Self::TooLong => "too_long",
            Self::NotPublic => "not_public",
        }
    }
}

/// The longest name the DNS allows, and the longest part of one.
pub const MAX_NAME: usize = 253;
pub const MAX_LABEL: usize = 63;

/// The name in its stored form, or why it is refused. Accepts what people paste: spaces around,
/// capitals, a final dot, an `https://` in front and a `/` after.
pub fn normalize(raw: &str) -> Result<String, Refusal> {
    let mut s = raw.trim();
    for scheme in ["https://", "http://"] {
        if s.len() >= scheme.len() && s[..scheme.len()].eq_ignore_ascii_case(scheme) {
            s = &s[scheme.len()..];
        }
    }
    let s = s.strip_suffix('/').unwrap_or(s);
    let s = s.strip_suffix('.').unwrap_or(s);
    if s.is_empty() {
        return Err(Refusal::Invalid);
    }
    if s.contains('*') {
        return Err(Refusal::Wildcard);
    }
    let numeric_end = s
        .rsplit('.')
        .next()
        .is_some_and(|t| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()));
    if s.starts_with('[') || numeric_end || s.parse::<std::net::IpAddr>().is_ok() {
        return Err(Refusal::Ip);
    }
    if s.chars()
        .any(|c| c.is_whitespace() || matches!(c, '/' | ':' | '@' | '?' | '#' | '\\' | '%'))
    {
        return Err(Refusal::Invalid);
    }
    // UTS 46 processing, as browsers do: Unicode names become punycode, capitals lower-case.
    let ascii = match url::Host::parse(s) {
        Ok(url::Host::Domain(d)) => d,
        // Forms such as `127.1` or `0x7f.1` that the URL standard reads as an IPv4 address.
        Ok(url::Host::Ipv4(_) | url::Host::Ipv6(_)) => return Err(Refusal::Ip),
        Err(_) => return Err(Refusal::Invalid),
    };
    check(&ascii)?;
    Ok(ascii)
}

/// Whether `name` is already in the stored form: what the manager and the platforms accept from the
/// API, without trusting it did the work.
pub fn is_normalized(name: &str) -> bool {
    check(name).is_ok() && name.bytes().all(|b| !b.is_ascii_uppercase())
}

fn check(name: &str) -> Result<(), Refusal> {
    if name.len() > MAX_NAME {
        return Err(Refusal::TooLong);
    }
    let labels: Vec<&str> = name.split('.').collect();
    for l in &labels {
        if l.len() > MAX_LABEL {
            return Err(Refusal::TooLong);
        }
        let b = l.as_bytes();
        let ldh = !b.is_empty()
            && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
            && b[0] != b'-'
            && b[b.len() - 1] != b'-';
        if !ldh {
            return Err(Refusal::Invalid);
        }
    }
    if labels.len() < 2 {
        return Err(Refusal::NotPublic);
    }
    // A top-level domain is never all digits (RFC 3696 §2): `1.2.3.4` is an address.
    if labels
        .last()
        .is_some_and(|t| t.bytes().all(|c| c.is_ascii_digit()))
    {
        return Err(Refusal::Ip);
    }
    Ok(())
}

/// The host of a URL such as `BRAGNAN_PUBLIC_URL`, lower-case and without its port.
pub fn host_of(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    match u.host()? {
        url::Host::Domain(d) => Some(d.trim_end_matches('.').to_ascii_lowercase()),
        url::Host::Ipv4(ip) => Some(ip.to_string()),
        url::Host::Ipv6(ip) => Some(ip.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_stored_in_one_form() {
        for (raw, stored) in [
            ("Example.COM", "example.com"),
            ("  www.example.com.  ", "www.example.com"),
            ("https://Bragnan.example.org/", "bragnan.example.org"),
            ("bücher.example", "xn--bcher-kva.example"),
            ("xn--bcher-kva.example", "xn--bcher-kva.example"),
            ("a-b.c0.example", "a-b.c0.example"),
        ] {
            assert_eq!(normalize(raw).as_deref(), Ok(stored), "{raw}");
            assert!(is_normalized(stored), "{stored}");
        }
    }

    #[test]
    fn what_is_not_one_name_is_refused() {
        for (raw, why) in [
            ("", Refusal::Invalid),
            ("   ", Refusal::Invalid),
            ("203.0.113.7", Refusal::Ip),
            ("[2001:db8::1]", Refusal::Ip),
            ("2001:db8::1", Refusal::Ip),
            ("127.1", Refusal::Ip),
            ("1.2.3.4.5", Refusal::Ip),
            ("*.example.com", Refusal::Wildcard),
            ("localhost", Refusal::NotPublic),
            ("example.com:8443", Refusal::Invalid),
            ("example.com/path", Refusal::Invalid),
            ("ex ample.com", Refusal::Invalid),
            ("user@example.com", Refusal::Invalid),
            ("-a.example.com", Refusal::Invalid),
            ("a-.example.com", Refusal::Invalid),
            ("a..example.com", Refusal::Invalid),
            ("under_score.example.com", Refusal::Invalid),
        ] {
            assert_eq!(normalize(raw), Err(why), "{raw:?}");
        }
        let long_label = format!("{}.example", "a".repeat(64));
        assert_eq!(normalize(&long_label), Err(Refusal::TooLong));
        let long_name = format!("{}example", "abcdefghi.".repeat(25));
        assert_eq!(normalize(&long_name), Err(Refusal::TooLong));
        assert_eq!(Refusal::NotPublic.code(), "not_public");
    }

    #[test]
    fn the_stored_form_is_checked_without_changing_it() {
        assert!(!is_normalized("Example.com"));
        assert!(!is_normalized("example.com."));
        assert!(!is_normalized("bücher.example"));
        assert!(!is_normalized("example.com\nBRAGNAN_MASTER_KEY=x"));
        assert!(!is_normalized("example.com;reboot"));
    }

    #[test]
    fn the_host_of_the_public_url() {
        assert_eq!(
            host_of("https://Bragnan.Example.com").as_deref(),
            Some("bragnan.example.com")
        );
        assert_eq!(host_of("http://localhost:3000").as_deref(), Some("localhost"));
        assert_eq!(host_of("http://203.0.113.7").as_deref(), Some("203.0.113.7"));
        assert_eq!(host_of("not a url"), None);
    }
}
