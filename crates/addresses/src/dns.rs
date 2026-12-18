//! Checks a mail domain's DNS records: MX (to receive), SPF and DKIM (to be allowed to send) and
//! DMARC (what receivers do with mail that fails them). Lookups are DNS over HTTPS (the JSON form
//! that Cloudflare and Google answer), so they leave through the egress guard like any other
//! request: HTTPS to a public address only.
//!
//! The instance's own domains (ADR-0075) are proved through the same resolver: A and AAAA records,
//! with the aliases (CNAME) the resolver followed to reach them.

use std::time::Duration;

use bragnan_net::{Policy, reqwest};
use serde::{Deserialize, Serialize};

use crate::relaynest::DnsRecord;

/// What a record of the domain looks like on the internet now.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = MailDnsCheck)]
pub struct Checked {
    #[serde(flatten)]
    pub record: DnsRecord,
    /// The record is published as it should be.
    pub found: bool,
    /// What the lookup found at that name and type (at most a few values).
    pub observed: Vec<String>,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(rename = "Status")]
    status: u32,
    #[serde(rename = "Answer", default)]
    answer: Vec<Rr>,
}

#[derive(Deserialize)]
struct Rr {
    #[serde(rename = "type")]
    kind: u16,
    data: String,
}

fn type_code(kind: &str) -> Option<u16> {
    match kind {
        "A" => Some(1),
        "AAAA" => Some(28),
        "CNAME" => Some(5),
        "MX" => Some(15),
        "TXT" => Some(16),
        _ => None,
    }
}

/// Loopback stand-ins are allowed outside production (the configuration refuses them there).
fn policy_for(endpoint: &bragnan_net::Url) -> Policy {
    let loopback = endpoint
        .host_str()
        .is_some_and(|h| h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback()));
    if loopback {
        Policy::AllowPrivate
    } else {
        Policy::PublicOnly
    }
}

/// The values published at `name` for `kind`; empty when there are none. `None` when the
/// resolver could not be asked.
pub async fn lookup(endpoint: &str, name: &str, kind: &str) -> Option<Vec<String>> {
    lookup_with_aliases(endpoint, name, kind)
        .await
        .map(|(values, _)| values)
}

/// Like [`lookup`], with the aliases (CNAME targets, lower-case and without the final dot) the
/// resolver followed from `name` to the values.
pub async fn lookup_with_aliases(
    endpoint: &str,
    name: &str,
    kind: &str,
) -> Option<(Vec<String>, Vec<String>)> {
    let code = type_code(kind)?;
    let mut url = bragnan_net::validate_url(endpoint).ok()?;
    url.query_pairs_mut()
        .append_pair("name", name)
        .append_pair("type", kind);
    let client = bragnan_net::client_for(&url, policy_for(&url), Duration::from_secs(10))
        .await
        .ok()?;
    let res = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/dns-json")
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let bytes = res.bytes().await.ok()?;
    if bytes.len() > 64 * 1024 {
        return None;
    }
    let a: Answer = serde_json::from_slice(&bytes).ok()?;
    // 3 is NXDOMAIN: the name has no records, which is an answer.
    if a.status != 0 && a.status != 3 {
        return None;
    }
    Some(split(code, a.answer))
}

/// The values of type `code` and, when another type was asked for, the aliases on the way.
fn split(code: u16, answer: Vec<Rr>) -> (Vec<String>, Vec<String>) {
    let mut values = Vec::new();
    let mut aliases = Vec::new();
    for r in answer {
        if r.kind == code {
            if values.len() < 10 {
                values.push(if code == 16 { txt(&r.data) } else { r.data });
            }
        } else if r.kind == 5 && aliases.len() < 10 {
            aliases.push(host(&r.data));
        }
    }
    (values, aliases)
}

/// A TXT value as one string: `"v=spf1 " "include:x -all"` becomes `v=spf1 include:x -all`.
fn txt(data: &str) -> String {
    let d = data.trim();
    if !d.starts_with('"') {
        return d.to_owned();
    }
    let mut out = String::new();
    let mut inside = false;
    let mut escaped = false;
    for c in d.chars() {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' && inside {
            escaped = true;
        } else if c == '"' {
            inside = !inside;
        } else if inside {
            out.push(c);
        }
    }
    out
}

fn host(s: &str) -> String {
    s.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn squeeze(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Whether what is published satisfies the record.
pub fn satisfied(record: &DnsRecord, observed: &[String]) -> bool {
    match (record.kind.as_str(), record.purpose.as_str()) {
        ("TXT", "spf" | "mail_from_spf") => {
            let spf: Vec<&String> = observed
                .iter()
                .filter(|v| v.trim_start().starts_with("v=spf1"))
                .collect();
            // Two SPF records make both invalid.
            if spf.len() != 1 {
                return false;
            }
            match record.spf_mechanism.as_deref() {
                Some(m) => spf[0].split_whitespace().any(|t| t.eq_ignore_ascii_case(m)),
                None => squeeze(spf[0]) == squeeze(&record.value),
            }
        }
        // Any DMARC policy counts: an administrator may already have a stricter one.
        ("TXT", "dmarc") => observed
            .iter()
            .any(|v| v.trim_start().to_ascii_uppercase().starts_with("V=DMARC1")),
        ("TXT", _) => observed.iter().any(|v| squeeze(v) == squeeze(&record.value)),
        ("CNAME", _) => observed.iter().any(|v| host(v) == host(&record.value)),
        ("MX", _) => observed.iter().any(|v| {
            v.split_whitespace()
                .last()
                .is_some_and(|h| host(h) == host(&record.value))
        }),
        _ => false,
    }
}

/// Looks every record up. A record whose lookup failed counts as not found.
pub async fn check(endpoint: &str, records: &[DnsRecord]) -> Vec<Checked> {
    let mut out = Vec::with_capacity(records.len());
    for r in records {
        let observed = lookup(endpoint, &r.name, &r.kind).await.unwrap_or_default();
        out.push(Checked {
            found: satisfied(r, &observed),
            record: r.clone(),
            observed,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(kind: &str, purpose: &str, value: &str, mechanism: Option<&str>) -> DnsRecord {
        DnsRecord {
            kind: kind.into(),
            name: "example.test".into(),
            value: value.into(),
            priority: None,
            purpose: purpose.into(),
            required: true,
            spf_mechanism: mechanism.map(str::to_owned),
        }
    }

    #[test]
    fn txt_values_are_joined_and_unquoted() {
        assert_eq!(
            txt(r#""v=spf1 " "include:x.test -all""#),
            "v=spf1 include:x.test -all"
        );
        assert_eq!(txt(r#""a\"b""#), "a\"b");
        assert_eq!(txt("plain"), "plain");
    }

    #[test]
    fn spf_needs_one_record_with_the_mechanism() {
        let r = rec(
            "TXT",
            "spf",
            "v=spf1 include:amazonses.com ~all",
            Some("include:amazonses.com"),
        );
        let ok = vec!["v=spf1 include:_spf.other.test include:amazonses.com -all".to_owned()];
        assert!(satisfied(&r, &ok));
        assert!(!satisfied(&r, &["v=spf1 -all".to_owned()]));
        let two = vec![ok[0].clone(), "v=spf1 include:amazonses.com ~all".to_owned()];
        assert!(!satisfied(&r, &two), "two SPF records are an error");
        assert!(!satisfied(&r, &[]));
    }

    #[test]
    fn dkim_cname_mx_and_dmarc() {
        let dkim = rec("TXT", "dkim", "p=AB12 CD34", None);
        assert!(satisfied(&dkim, &["p=AB12CD34".to_owned()]));
        let cname = rec("CNAME", "dkim", "abc.dkim.amazonses.com", None);
        assert!(satisfied(&cname, &["ABC.dkim.amazonses.com.".to_owned()]));
        assert!(!satisfied(&cname, &["other.test.".to_owned()]));
        let mx = rec("MX", "mx", "inbound-smtp.eu-west-1.amazonaws.com", None);
        assert!(satisfied(
            &mx,
            &["10 inbound-smtp.eu-west-1.amazonaws.com.".to_owned()]
        ));
        let dmarc = rec("TXT", "dmarc", "v=DMARC1; p=none", None);
        assert!(satisfied(
            &dmarc,
            &["v=DMARC1; p=reject; rua=mailto:x@y.test".to_owned()]
        ));
        assert!(!satisfied(&dmarc, &["v=spf1 -all".to_owned()]));
    }

    #[test]
    fn addresses_come_with_the_aliases_followed_to_them() {
        let rr = |kind: u16, data: &str| Rr {
            kind,
            data: data.to_owned(),
        };
        let (values, aliases) = split(
            1,
            vec![
                rr(5, "Bragnan.Example.com."),
                rr(1, "203.0.113.7"),
                rr(28, "2001:db8::7"),
            ],
        );
        assert_eq!(values, ["203.0.113.7"]);
        assert_eq!(aliases, ["bragnan.example.com"]);
        let (values, aliases) = split(5, vec![rr(5, "bragnan.example.com.")]);
        assert_eq!(values, ["bragnan.example.com."]);
        assert!(aliases.is_empty());
    }

    #[test]
    fn only_loopback_stand_ins_are_reached_without_the_public_rule() {
        let local =
            bragnan_net::validate_url("http://127.0.0.1:9/dns-query").unwrap_or_else(|_| unreachable!());
        assert_eq!(policy_for(&local), Policy::AllowPrivate);
        let public = bragnan_net::validate_url("https://cloudflare-dns.com/dns-query")
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(policy_for(&public), Policy::PublicOnly);
        let private =
            bragnan_net::validate_url("http://10.0.0.1/dns-query").unwrap_or_else(|_| unreachable!());
        assert_eq!(policy_for(&private), Policy::PublicOnly);
    }
}
