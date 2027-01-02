//! Ready-made APIs (`services.json`): where each one is, how it is signed in to, where to make a
//! key and what it can do. Every entry was read from the service's own documentation.
//!
//! The file holds no secret and nothing about a person. The words shown on screen (what a service
//! is for) are in the translation catalogs (`apis.services.<id>`).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use bragnan_core::error::Error;
use serde::{Deserialize, Serialize};

use crate::{Auth, Kind, Operation, OperationKind, Target, words};

/// Stands for the part of an address that is the person's own ("acme" of `acme.atlassian.net`).
const DOMAIN: &str = "{domain}";
/// Stands for the whole address of a service people host themselves.
const ADDRESS: &str = "{address}";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub base_url: String,
    pub auth: Auth,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The only names `{domain}` can take (a region), when there are few.
    #[serde(default)]
    pub choices: Vec<String>,
    /// The usual address of a service people may also host themselves.
    pub default_address: Option<String>,
    /// Where a person makes a key; `None` when the service explains it nowhere.
    pub key_url: Option<String>,
    pub docs_url: String,
    pub openapi_url: Option<String>,
    pub check: Check,
    pub category: String,
    #[serde(default)]
    pub read_posts: Vec<String>,
    /// The only GET paths that just read, when a GET of this service may change something.
    #[serde(default)]
    pub read_gets: Vec<String>,
    #[serde(default)]
    pub operations: Vec<ListedOperation>,
}

/// The cheapest call that proves a key works.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Check {
    Graphql {
        query: String,
    },
    Rest {
        method: String,
        path: String,
        /// For an API that is asked everything in a body.
        #[serde(default)]
        body: Option<serde_json::Value>,
    },
}

/// An operation written by hand, for a service without a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ListedOperation {
    pub method: String,
    pub path: String,
    pub summary: String,
    #[serde(default)]
    pub params: Vec<Param>,
    /// The body, in a few words.
    #[serde(default)]
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ApiParam)]
pub struct Param {
    pub name: String,
    /// `path`, `query` or `header`.
    #[serde(rename = "in")]
    pub place: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub about: String,
}

/// What a person types to complete the address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
#[schema(as = ApiAsks)]
pub enum Asks {
    /// Nothing: the address is the same for everyone.
    Nothing,
    /// Their name at the service (`acme`).
    Domain,
    /// The address of their own server.
    Address,
}

static SERVICES: LazyLock<Vec<Service>> =
    LazyLock::new(|| match serde_json::from_str(include_str!("../services.json")) {
        Ok(services) => services,
        Err(e) => {
            // A test reads the file, so this never ships.
            tracing::error!(error = %e, "the list of ready-made APIs cannot be read");
            Vec::new()
        }
    });

pub fn all() -> &'static [Service] {
    &SERVICES
}

pub fn find(id: &str) -> Option<&'static Service> {
    every().find(|s| s.id == id)
}

#[cfg(not(feature = "testing"))]
fn every() -> impl Iterator<Item = &'static Service> {
    SERVICES.iter()
}

#[cfg(feature = "testing")]
fn every() -> impl Iterator<Item = &'static Service> {
    SERVICES.iter().chain(crate::testing::services())
}

/// The ready-made service at this very address, with what [`Service::asks`] asks for: `None` for an address
/// nobody knows, and for a service people run on a server of their own.
pub fn at(base_url: &str) -> Option<(&'static Service, Option<String>)> {
    let same = |a: &str, b: &str| {
        let read = |u: &str| bragnan_net::Url::parse(u.trim().trim_end_matches('/')).ok();
        read(a).is_some() && read(a) == read(b)
    };
    every().find_map(|s| {
        let address = match s.asks() {
            Asks::Nothing => None,
            Asks::Domain => Some(s.domain(base_url).ok()?),
            Asks::Address => return None,
        };
        let target = s.target(address.as_deref()).ok()?;
        same(&target.base_url, base_url).then_some((s, address))
    })
}

impl Service {
    pub fn asks(&self) -> Asks {
        if self.base_url.contains(ADDRESS) {
            Asks::Address
        } else if self.base_url.contains(DOMAIN) {
            Asks::Domain
        } else {
            Asks::Nothing
        }
    }

    /// The rules of a connection to this service. `address`: what [`Service::asks`] asks for.
    pub fn target(&self, address: Option<&str>) -> Result<Target, Error> {
        let address = address.map(str::trim).filter(|a| !a.is_empty());
        let base_url = match (self.asks(), address) {
            (Asks::Nothing, _) => self.base_url.clone(),
            (_, None) => return Err(Error::field("address", "required")),
            (Asks::Domain, Some(given)) => self.base_url.replace(DOMAIN, &self.domain(given)?),
            (Asks::Address, Some(given)) => {
                let given = if given.contains("://") {
                    given.to_owned()
                } else {
                    format!("https://{given}")
                };
                let url =
                    bragnan_net::validate_url(&given).map_err(|_| Error::field("address", "invalid"))?;
                if url.query().is_some() {
                    return Err(Error::field("address", "invalid"));
                }
                self.base_url.replace(ADDRESS, url.as_str().trim_end_matches('/'))
            }
        };
        Ok(Target {
            kind: self.kind,
            base_url,
            auth: self.auth.clone(),
            headers: self.headers.clone(),
            secret_headers: BTreeMap::new(),
            openapi_url: self.openapi_url.clone(),
            docs_url: Some(self.docs_url.clone()),
            read_posts: self.read_posts.clone(),
            read_gets: self.read_gets.clone(),
            check: Some(self.check.clone()),
            operations: self.operations.clone(),
        })
    }

    /// The name at the service, also when the whole address was typed or pasted: `acme` of
    /// `https://acme.atlassian.net/jira`.
    fn domain(&self, given: &str) -> Result<String, Error> {
        let invalid = || Error::field("address", "invalid");
        let given = given.to_ascii_lowercase();
        let host = given
            .split("://")
            .last()
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_default();
        let template = self.base_url.split("://").last().unwrap_or_default();
        let template = template.split('/').next().unwrap_or_default();
        let (before, after) = template.split_once(DOMAIN).ok_or_else(invalid)?;
        let name = host
            .strip_prefix(before)
            .filter(|_| !before.is_empty())
            .unwrap_or(host);
        let name = name
            .strip_suffix(after)
            .filter(|_| !after.is_empty())
            .unwrap_or(name);
        if !self.choices.is_empty() && !self.choices.iter().any(|c| c == name) {
            return Err(invalid());
        }
        let ok = !name.is_empty()
            && name.len() <= 100
            && !name.starts_with('-')
            && !name.ends_with('-')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if ok { Ok(name.to_owned()) } else { Err(invalid()) }
    }
}

impl ListedOperation {
    /// Checked and written like an operation of a document.
    pub fn operation(&self) -> Result<Operation, Error> {
        let invalid = || Error::field("operations", "invalid");
        let method = self.method.trim().to_ascii_uppercase();
        if !["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"].contains(&method.as_str()) {
            return Err(invalid());
        }
        let path = self.path.trim();
        if !path.starts_with('/') || path.len() > 500 || path.contains(char::is_whitespace) {
            return Err(invalid());
        }
        let mut lines = vec![format!("{method} {path}")];
        for p in self.params.iter().take(60) {
            let required = if p.required || p.place == "path" {
                ", required"
            } else {
                ""
            };
            lines.push(format!(
                "- {} {}{required}: {}",
                crate::short(&p.place, 10),
                crate::short(&p.name, 100),
                crate::short(&p.about, 200)
            ));
        }
        if let Some(body) = self.body.as_deref().filter(|b| !b.trim().is_empty()) {
            lines.push(format!("Body (application/json): {}", crate::short(body, 2_000)));
        }
        Ok(Operation {
            kind: OperationKind::Rest,
            name: format!("{method} {path}"),
            method: Some(method),
            path: Some(path.to_owned()),
            summary: crate::short(&self.summary, 200),
            detail: lines.join("\n"),
        })
    }
}

/// The words of an operation, as the search reads them.
pub fn search_words(o: &Operation) -> String {
    let mut text = words(&[
        o.method.as_deref().unwrap_or_default(),
        &o.name,
        o.path.as_deref().unwrap_or_default(),
        &o.summary,
    ]);
    if text.len() > 1_500 {
        text = text.chars().take(1_500).collect();
    }
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn a_service_is_known_by_its_address() {
        let known = |url: &str| at(url).map(|(s, address)| (s.id.as_str(), address));
        assert_eq!(known("https://discord.com/api/v10/"), Some(("discord", None)));
        assert_eq!(
            known("https://acme.atlassian.net"),
            Some(("jira", Some("acme".into())))
        );
        for unknown in [
            "https://discord.com/api",
            "https://discord.com.evil.example/api/v10",
            "http://discord.com/api/v10",
            "https://api.example.com",
            "",
        ] {
            assert_eq!(known(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn every_service_is_complete() {
        let list: Vec<Service> = serde_json::from_str(include_str!("../services.json")).unwrap();
        assert!(list.len() >= 30, "{} services", list.len());
        let mut ids = BTreeSet::new();
        for s in &list {
            let id = &s.id;
            assert!(ids.insert(id.clone()), "{id} twice");
            assert!(
                id.len() <= 16 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
                "{id}"
            );
            let address = match s.asks() {
                Asks::Nothing => None,
                Asks::Domain => Some(s.choices.first().map_or("acme", String::as_str)),
                Asks::Address => Some("https://home.example.org"),
            };
            let target = crate::Setup::Service {
                service: id.clone(),
                address: address.map(str::to_owned),
            }
            .target(&[])
            .unwrap_or_else(|e| panic!("{id}: {e:?}"));
            assert!(!target.base_url.contains('{'), "{id}");
            for url in s.key_url.iter().chain([&s.docs_url]) {
                assert!(url.starts_with("https://"), "{id}: {url}");
            }
            match (&s.kind, &s.check) {
                (Kind::Graphql, Check::Graphql { query }) => {
                    assert_eq!(
                        crate::graphql::does(query),
                        Ok(crate::graphql::Does::Read),
                        "{id}"
                    );
                }
                (Kind::Rest, Check::Rest { path, .. }) => {
                    crate::http::address(&target.base_url, path, None, &s.auth)
                        .unwrap_or_else(|e| panic!("{id}: {e:?}"));
                    assert!(
                        s.openapi_url.is_some() || s.operations.len() >= 5 || !s.read_posts.is_empty(),
                        "{id} says nothing of what it can do"
                    );
                }
                _ => panic!("{id}: the check does not fit the kind"),
            }
            for o in &s.operations {
                o.operation().unwrap_or_else(|e| panic!("{id} {}: {e:?}", o.path));
            }
        }
        assert!(list.is_sorted_by(|a, b| a.id < b.id), "sorted by id");
    }

    #[test]
    fn a_name_is_read_from_whatever_was_typed() {
        let mut s = all()[0].clone();
        s.choices.clear();
        s.base_url = "https://{domain}.atlassian.net".into();
        for given in [
            "acme",
            "ACME",
            "acme.atlassian.net",
            "https://acme.atlassian.net/jira/x",
        ] {
            assert_eq!(
                s.target(Some(given)).unwrap().base_url,
                "https://acme.atlassian.net",
                "{given}"
            );
        }
        for bad in ["", "evil.example/", "a.b", "acme@evil", "-a"] {
            assert!(s.target(Some(bad)).is_err(), "{bad}");
        }
        s.base_url = "{address}/api".into();
        assert_eq!(
            s.target(Some("home.example.org/")).unwrap().base_url,
            "https://home.example.org/api"
        );
        assert_eq!(
            s.target(Some("http://192.168.1.4:8123")).unwrap().base_url,
            "http://192.168.1.4:8123/api"
        );
        assert!(s.target(Some("https://a:b@home.example.org")).is_err());
    }
}
