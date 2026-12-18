//! The records a domain needs, and whether they are published: through the DNS over HTTPS resolver
//! the email domain's checks use (`bragnan_addresses::dns`, `BRAGNAN_DNS_JSON_URL`).

use std::net::IpAddr;

use bragnan_addresses::dns;
use serde::Serialize;

use crate::{TXT_LABEL, TXT_PREFIX};

/// Why a record is not right yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = DomainRecordProblem)]
pub enum Problem {
    /// Nothing is published at that name yet: not created, or not visible everywhere yet (a change
    /// can take from minutes to a day, depending on the DNS host).
    Missing,
    /// Something else is published there.
    WrongValue,
    /// The resolver did not answer: nothing can be said.
    LookupFailed,
    /// The main domain has no address to point to (it is not a public name, or does not resolve).
    MainUnresolved,
}

impl Problem {
    pub fn code(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::WrongValue => "wrong_value",
            Self::LookupFailed => "lookup_failed",
            Self::MainUnresolved => "main_unresolved",
        }
    }
}

/// A record to create at the domain's DNS host.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = DomainRecord)]
pub struct Record {
    /// TXT, A, AAAA or CNAME.
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    /// What to publish. Empty for an address the main domain does not have yet.
    pub value: String,
    /// `ownership` (TXT), `address` (A or AAAA) or `alias` (CNAME, instead of the addresses).
    pub purpose: String,
    /// The alias is an alternative to the addresses, for a subdomain only.
    pub required: bool,
}

/// A record and what the resolver found for it.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[schema(as = DomainRecordCheck)]
pub struct Checked {
    #[serde(flatten)]
    pub record: Record,
    /// It is published as it should be.
    pub found: bool,
    /// Why not, when it is not.
    pub problem: Option<Problem>,
    /// What the resolver found at that name and type (at most a few values).
    pub observed: Vec<String>,
}

/// The result of a check.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub ok: bool,
    /// The first problem, as a code.
    pub error: Option<String>,
    pub records: Vec<Checked>,
}

/// The records an administrator creates for `domain`, given the main domain and its addresses.
pub fn records(domain: &str, token: &str, main: &str, addresses: &[String]) -> Vec<Record> {
    let mut out = vec![Record {
        kind: "TXT".into(),
        name: format!("{TXT_LABEL}.{domain}"),
        value: format!("{TXT_PREFIX}{token}"),
        purpose: "ownership".into(),
        required: true,
    }];
    if addresses.is_empty() {
        out.push(Record {
            kind: "A".into(),
            name: domain.into(),
            value: String::new(),
            purpose: "address".into(),
            required: true,
        });
    }
    for a in addresses {
        out.push(Record {
            kind: if a.contains(':') { "AAAA" } else { "A" }.into(),
            name: domain.into(),
            value: a.clone(),
            purpose: "address".into(),
            required: true,
        });
    }
    if bragnan_core::hostname::is_normalized(main) {
        out.push(Record {
            kind: "CNAME".into(),
            name: domain.into(),
            value: main.into(),
            purpose: "alias".into(),
            required: false,
        });
    }
    out
}

fn parse_ip(s: &str) -> Option<IpAddr> {
    s.trim().parse().ok()
}

/// The addresses of the main domain: itself when it is an address, else what the DNS says.
/// `None` when the resolver did not answer.
pub async fn main_addresses(dns_url: &str, main: &str) -> Option<Vec<String>> {
    if let Some(ip) = parse_ip(main) {
        return Some(vec![ip.to_string()]);
    }
    let v4 = dns::lookup(dns_url, main, "A").await?;
    let v6 = dns::lookup(dns_url, main, "AAAA").await.unwrap_or_default();
    let mut out: Vec<String> = v4
        .iter()
        .chain(v6.iter())
        .filter_map(|a| parse_ip(a))
        .map(|ip| ip.to_string())
        .collect();
    out.sort();
    out.dedup();
    Some(out)
}

/// What the resolver said for the domain's A and AAAA records: values and aliases followed,
/// `None` when it did not answer.
type Lookup = Option<(Vec<String>, Vec<String>)>;

/// Whether `domain` reaches this server: an alias of the main domain, or addresses that are all
/// the main domain's (`addresses`, `None` when they could not be looked up).
pub async fn reach(dns_url: &str, domain: &str, main: &str, addresses: Option<&[String]>) -> Outcome {
    let v4 = dns::lookup_with_aliases(dns_url, domain, "A").await;
    let v6 = dns::lookup_with_aliases(dns_url, domain, "AAAA").await;
    judge(domain, main, addresses, v4, v6)
}

/// The verdict on the address records, from what the resolver said.
fn judge(domain: &str, main: &str, addresses: Option<&[String]>, v4: Lookup, v6: Lookup) -> Outcome {
    let failed = v4.is_none() || v6.is_none();
    let (a, mut aliases) = v4.unwrap_or_default();
    let (aaaa, more) = v6.unwrap_or_default();
    aliases.extend(more);
    aliases.sort();
    aliases.dedup();
    let observed: Vec<String> = a.iter().chain(aaaa.iter()).cloned().collect();
    let aliased = aliases.iter().any(|h| h == main);
    let expected: Vec<IpAddr> = addresses
        .unwrap_or_default()
        .iter()
        .filter_map(|a| parse_ip(a))
        .collect();
    let all_ours = !observed.is_empty()
        && observed
            .iter()
            .all(|o| parse_ip(o).is_some_and(|ip| expected.contains(&ip)));
    let verdict = if aliased || (addresses.is_some() && all_ours) {
        None
    } else if addresses.is_none() || failed {
        Some(Problem::LookupFailed)
    } else if expected.is_empty() {
        Some(Problem::MainUnresolved)
    } else if observed.is_empty() {
        Some(Problem::Missing)
    } else {
        Some(Problem::WrongValue)
    };
    let records = records(domain, "", main, addresses.unwrap_or_default())
        .into_iter()
        .filter(|r| r.purpose != "ownership")
        .map(|record| {
            let (found, problem, seen) = if record.purpose == "alias" {
                let problem = if aliases.is_empty() {
                    Problem::Missing
                } else {
                    Problem::WrongValue
                };
                (aliased, problem, aliases.clone())
            } else {
                let six = record.kind == "AAAA";
                let seen: Vec<String> = observed
                    .iter()
                    .filter(|o| o.contains(':') == six)
                    .cloned()
                    .collect();
                let here =
                    parse_ip(&record.value).is_some_and(|v| seen.iter().any(|o| parse_ip(o) == Some(v)));
                // When the verdict is good, a record that is not there is simply not published.
                let problem = verdict.unwrap_or(Problem::Missing);
                (aliased || here, problem, seen)
            };
            Checked {
                record,
                found,
                problem: (!found).then_some(problem),
                observed: seen,
            }
        })
        .collect();
    Outcome {
        ok: verdict.is_none(),
        error: verdict.map(|p| p.code().to_owned()),
        records,
    }
}

/// The ownership record: the token, published at `_bragnan.<domain>`.
async fn ownership(dns_url: &str, domain: &str, token: &str) -> Checked {
    let record = records(domain, token, "", &[]).remove(0);
    let observed = dns::lookup(dns_url, &record.name, "TXT").await;
    let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let (found, problem) = match &observed {
        None => (false, Some(Problem::LookupFailed)),
        Some(v) if v.is_empty() => (false, Some(Problem::Missing)),
        Some(v) if v.iter().any(|o| squeeze(o) == squeeze(&record.value)) => (true, None),
        Some(_) => (false, Some(Problem::WrongValue)),
    };
    Checked {
        record,
        found,
        problem,
        observed: observed.unwrap_or_default(),
    }
}

/// The whole check of a domain. `ownership_needed`: the token must be published (a new domain);
/// a domain verified once only needs to keep reaching the server.
pub async fn check(
    dns_url: &str,
    domain: &str,
    token: &str,
    main: &str,
    addresses: Option<&[String]>,
    ownership_needed: bool,
) -> Outcome {
    let owner = ownership(dns_url, domain, token).await;
    let mut out = reach(dns_url, domain, main, addresses).await;
    if ownership_needed && !owner.found {
        out.ok = false;
        out.error = owner.problem.map(|p| p.code().to_owned());
    }
    out.records.insert(0, owner);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_records_say_what_to_create() {
        let r = records(
            "mydomain.example",
            "0123",
            "bragnan.example.org",
            &["203.0.113.7".into(), "2001:db8::7".into()],
        );
        let kinds: Vec<(&str, &str, &str, bool)> = r
            .iter()
            .map(|r| (r.kind.as_str(), r.name.as_str(), r.value.as_str(), r.required))
            .collect();
        assert_eq!(
            kinds,
            [
                (
                    "TXT",
                    "_bragnan.mydomain.example",
                    "bragnan-verification=0123",
                    true
                ),
                ("A", "mydomain.example", "203.0.113.7", true),
                ("AAAA", "mydomain.example", "2001:db8::7", true),
                ("CNAME", "mydomain.example", "bragnan.example.org", false),
            ]
        );
        // A main domain without an address still names the record, without a value; and an
        // address as the main "domain" offers no alias.
        let r = records("a.example", "t", "203.0.113.7", &[]);
        assert_eq!(r.len(), 2);
        assert_eq!((r[1].kind.as_str(), r[1].value.as_str()), ("A", ""));
    }

    fn found(values: &[&str], aliases: &[&str]) -> Lookup {
        Some((
            values.iter().map(|v| (*v).to_owned()).collect(),
            aliases.iter().map(|v| (*v).to_owned()).collect(),
        ))
    }

    const MAIN: &str = "bragnan.example.org";

    fn ours() -> Vec<String> {
        vec!["203.0.113.7".into(), "2001:db8::7".into()]
    }

    fn verdict(o: &Outcome) -> Option<&str> {
        o.error.as_deref()
    }

    #[test]
    fn addresses_of_the_main_domain_reach_the_server() {
        let a = ours();
        let o = judge(
            "d.example",
            MAIN,
            Some(&a),
            found(&["203.0.113.7"], &[]),
            found(&[], &[]),
        );
        assert!(o.ok, "{o:?}");
        // The AAAA record is not published: reported, without failing the domain.
        let aaaa = o
            .records
            .iter()
            .find(|r| r.record.kind == "AAAA")
            .map(|r| (r.found, r.problem));
        assert_eq!(aaaa, Some((false, Some(Problem::Missing))));
        // IPv6 written another way is the same address.
        let o = judge(
            "d.example",
            MAIN,
            Some(&a),
            found(&[], &[]),
            found(&["2001:DB8:0::7"], &[]),
        );
        assert!(o.ok, "{o:?}");
    }

    #[test]
    fn an_alias_of_the_main_domain_reaches_the_server() {
        let a = ours();
        let o = judge(
            "www.d.example",
            MAIN,
            Some(&a),
            found(&["203.0.113.7"], &[MAIN]),
            found(&[], &[MAIN]),
        );
        assert!(o.ok);
        assert!(o.records.iter().all(|r| r.found), "{o:?}");
        // An alias somewhere else does not.
        let o = judge(
            "www.d.example",
            MAIN,
            Some(&a),
            found(&["198.51.100.1"], &["elsewhere.example"]),
            found(&[], &[]),
        );
        assert_eq!(verdict(&o), Some("wrong_value"));
        let alias = o
            .records
            .iter()
            .find(|r| r.record.purpose == "alias")
            .map(|r| r.problem);
        assert_eq!(alias, Some(Some(Problem::WrongValue)));
    }

    #[test]
    fn why_a_domain_does_not_reach_the_server() {
        let a = ours();
        let none = || found(&[], &[]);
        assert_eq!(
            verdict(&judge("d.example", MAIN, Some(&a), none(), none())),
            Some("missing")
        );
        // One address elsewhere is enough to send some visitors elsewhere.
        let o = judge(
            "d.example",
            MAIN,
            Some(&a),
            found(&["203.0.113.7", "198.51.100.1"], &[]),
            none(),
        );
        assert_eq!(verdict(&o), Some("wrong_value"));
        assert_eq!(
            verdict(&judge("d.example", MAIN, Some(&a), None, none())),
            Some("lookup_failed")
        );
        assert_eq!(
            verdict(&judge("d.example", MAIN, None, none(), none())),
            Some("lookup_failed")
        );
        let empty: Vec<String> = Vec::new();
        let o = judge(
            "d.example",
            "localhost",
            Some(&empty),
            found(&["203.0.113.7"], &[]),
            none(),
        );
        assert_eq!(verdict(&o), Some("main_unresolved"));
    }
}
