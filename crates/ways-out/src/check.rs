//! What sites see. Asked of Cloudflare, which tells anyone the address and the country they come from, by this
//! server and by the way out: the same address both times means that nothing goes through it.

use std::time::Duration;

use bragnan_net::way_out::{Failure, Out};
use bragnan_net::{NetError, Policy, download};

use crate::Seen;

/// By address, in IPv4 both times: a server with IPv6 would otherwise show two addresses of its own.
const WHERE: &str = "https://1.1.1.1/cdn-cgi/trace";
const WAIT: Duration = Duration::from_secs(20);
const MAX_ANSWER: usize = 4 * 1024;

/// `ip=203.0.113.7` and `loc=FR`, among other lines.
fn read(text: &str) -> Option<(String, Option<String>)> {
    let line = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)).map(str::trim);
    let ip: std::net::IpAddr = line("ip=")?.parse().ok()?;
    let country =
        line("loc=").filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()) && *c != "XX");
    Some((ip.to_string(), country.map(str::to_owned)))
}

async fn seen(out: Option<&Out>) -> Result<(String, Option<String>), NetError> {
    let mut res = download::fetch_by(WHERE, Policy::PublicOnly, WAIT, out).await?;
    let mut answer = Vec::new();
    while answer.len() < MAX_ANSWER {
        match res.chunk().await {
            Ok(Some(c)) => answer.extend_from_slice(&c),
            _ => break,
        }
    }
    read(&String::from_utf8_lossy(&answer)).ok_or(NetError::WayOut(Failure::Site))
}

/// Looks at this server from outside, directly and by `out`.
pub async fn look(out: &Out) -> Seen {
    let (direct, by) = tokio::join!(seen(None), seen(Some(out)));
    match by {
        Err(NetError::WayOut(f)) => Seen::Nothing(f),
        Err(_) => Seen::Nothing(out.why().unwrap_or(Failure::Site)),
        // A server that reaches nothing by itself has no address to compare with.
        Ok((ip, country)) if direct.is_ok_and(|(own, _)| own == ip) => Seen::Same(ip, country),
        Ok((ip, country)) => Seen::Address(ip, country),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_and_the_country_are_read() {
        let trace = "fl=1f1\nh=1.1.1.1\nip=203.0.113.7\nts=1.2\nloc=FR\ntls=TLSv1.3\n";
        assert_eq!(read(trace), Some(("203.0.113.7".into(), Some("FR".into()))));
        assert_eq!(
            read("ip=203.0.113.7\nloc=XX\n"),
            Some(("203.0.113.7".into(), None))
        );
        assert_eq!(read("<html>ip=no</html>"), None);
        assert_eq!(read("ip=<script>\nloc=FR"), None);
    }
}
