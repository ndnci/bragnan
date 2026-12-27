// cspell:ignore preferredlanguage sizelimit timelimit
//! Sign-in with the passwords of an LDAP directory (ADR-0208): OpenLDAP, Active Directory, LLDAP, FreeIPA…
//!
//! What somebody typed finds one entry, and one only; the directory then says whether the password is the one of
//! that entry. Bragnan never keeps nor writes that password. An empty one is never sent: a directory takes it for
//! a visit without a name and answers yes, whoever it is.

use std::collections::HashMap;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_core::config::{LdapConfig, LdapSecurity};
use bragnan_core::{Error, ErrorKind};
use ldap3::{Ldap, LdapConnAsync, LdapConnSettings, LdapError, Scope, SearchEntry, SearchOptions, StdStream};

use crate::directory::{Person, Rules};
use crate::validate;

const STEP: Duration = Duration::from_secs(10);
/// A sign-in as a whole: whoever waits is in front of their screen.
const WHOLE: Duration = Duration::from_secs(20);
const MOST_TYPED: usize = 320;
const MOST_PASSWORD: usize = 1024;

const ATTRIBUTES: &[&str] = &[
    // What never changes for an entry, by directory.
    "entryUUID",
    "objectGUID",
    "ipaUniqueID",
    "nsUniqueId",
    "GUID",
    "mail",
    "userPrincipalName",
    "uid",
    "displayName",
    "cn",
    "givenName",
    "sn",
    "preferredLanguage",
    "memberOf",
];
const STABLE: &[&str] = &["entryuuid", "objectguid", "ipauniqueid", "nsuniqueid", "guid"];

/// The configured directory.
pub struct Directory {
    cfg: LdapConfig,
}

/// Why nobody could be asked for: the field of the setting to look at, and what is wrong with it.
type Failed = (&'static str, &'static str);

/// An entry, its attributes under lower-case names.
struct Entry {
    dn: String,
    values: HashMap<String, Vec<String>>,
}

impl Entry {
    fn new(found: SearchEntry) -> Self {
        let mut values: HashMap<String, Vec<String>> = found
            .attrs
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v))
            .collect();
        for (k, v) in found.bin_attrs {
            values.insert(k.to_ascii_lowercase(), v.iter().map(|b| hex(b)).collect());
        }
        // Sixteen bytes, which can happen to be letters: always written the same way.
        if let Some(id) = values.get_mut("objectguid") {
            for v in id.iter_mut().filter(|v| v.len() == 16) {
                *v = hex(v.as_bytes());
            }
        }
        Self { dn: found.dn, values }
    }

    fn one(&self, name: &str) -> Option<&str> {
        self.values
            .get(name)?
            .iter()
            .map(|v| v.trim())
            .find(|v| !v.is_empty())
    }

    fn text(&self, name: &str) -> Option<String> {
        self.one(name).map(str::to_owned)
    }

    /// The address of a mailbox, else the name of an account that is written like one.
    fn email(&self) -> Option<String> {
        ["mail", "userprincipalname"]
            .iter()
            .filter_map(|n| self.values.get(*n))
            .flatten()
            .find_map(|v| validate::email(v).ok())
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// The certificates of a PEM text, whatever became of its line ends on the way.
fn certificates(pem: &str) -> Option<Vec<Vec<u8>>> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let mut found = Vec::new();
    let mut rest = pem;
    while let Some((_, after)) = rest.split_once(BEGIN) {
        let (body, following) = after.split_once(END)?;
        let body: String = body
            .replace("\\n", "")
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        found.push(STANDARD.decode(body).ok()?);
        rest = following;
    }
    (!found.is_empty()).then_some(found)
}

fn unreachable() -> Error {
    Error::new(
        ErrorKind::Unavailable,
        "The company directory does not answer. Try again in a moment.",
    )
}

impl Directory {
    pub fn new(cfg: LdapConfig) -> Self {
        Self { cfg }
    }

    pub fn name(&self) -> &str {
        &self.cfg.name
    }

    pub(crate) fn rules(&self) -> Rules<'_> {
        Rules {
            link_by_email: self.cfg.link_by_email,
            create_accounts: self.cfg.create_accounts,
            owner_subject: None,
        }
    }

    /// The same for each sign-in, whatever the port and the encryption.
    fn issuer(&self) -> String {
        format!(
            "ldap://{}/{}",
            self.cfg.host.to_lowercase(),
            self.cfg.base_dn.to_lowercase()
        )
    }

    async fn open(&self) -> Result<Ldap, Failed> {
        let url = ("url", "unreachable");
        let clear = self.cfg.security == LdapSecurity::None;
        let tcp = bragnan_net::tcp::connect(
            &self.cfg.host,
            self.cfg.port,
            bragnan_net::Policy::AllowPrivate,
            !clear,
        )
        .await
        .map_err(|_| url)?;
        // Passwords go over this connection.
        if clear && !tcp.peer_addr().is_ok_and(|a| bragnan_net::is_non_public(a.ip())) {
            return Err(("encryption", "needs_encryption"));
        }
        let mut settings = LdapConnSettings::new()
            .set_conn_timeout(STEP)
            .set_std_stream(StdStream::Tcp(tcp.into_std().map_err(|_| url)?));
        if !clear {
            let trusted = match &self.cfg.ca_certificate {
                Some(pem) => certificates(pem).ok_or(("ca_certificate", "invalid"))?,
                None => vec![],
            };
            let tls =
                bragnan_net::tcp::tls_config_trusting(trusted).map_err(|_| ("ca_certificate", "invalid"))?;
            settings = settings
                .set_config(tls)
                .set_starttls(self.cfg.security == LdapSecurity::StartTls);
        }
        let scheme = if self.cfg.security == LdapSecurity::Tls {
            "ldaps"
        } else {
            "ldap"
        };
        let address = format!("{scheme}://{}:{}", self.cfg.host, self.cfg.port);
        let (conn, mut ldap) = LdapConnAsync::with_settings(settings, &address)
            .await
            .map_err(|e| {
                tracing::warn!(target: "bragnan::ldap", error = %e, "the directory could not be opened");
                url
            })?;
        tokio::spawn(async move {
            if let Err(e) = conn.drive().await {
                tracing::debug!(target: "bragnan::ldap", error = %e, "the connection to the directory ended");
            }
        });
        if let Some((dn, password)) = &self.cfg.bind {
            let said = ldap
                .with_timeout(STEP)
                .simple_bind(dn, password.expose())
                .await
                .map_err(|_| url)?;
            if said.rc != 0 {
                tracing::warn!(target: "bragnan::ldap", code = said.rc, "the directory refused the account that looks people up");
                return Err(("bind_dn", "refused"));
            }
        }
        Ok(ldap)
    }

    /// At most `most` entries, or `None` when the directory refused to say.
    async fn search(
        &self,
        ldap: &mut Ldap,
        filter: &str,
        attributes: &[&str],
        most: i32,
    ) -> Result<Option<Vec<Entry>>, Failed> {
        let answer = ldap
            .with_timeout(STEP)
            .with_search_options(SearchOptions::new().sizelimit(most).timelimit(10))
            .search(&self.cfg.base_dn, Scope::Subtree, filter, attributes)
            .await
            .map_err(|e| match e {
                LdapError::FilterParsing => ("filter", "invalid"),
                _ => ("url", "unreachable"),
            })?;
        // 4: there are more than what was asked for; 10: a part of them is on another server.
        if !matches!(answer.1.rc, 0 | 4 | 10) {
            tracing::warn!(target: "bragnan::ldap", code = answer.1.rc, "the directory refused a search");
            return Ok(None);
        }
        Ok(Some(
            answer
                .0
                .into_iter()
                .map(|e| Entry::new(SearchEntry::construct(e)))
                .collect(),
        ))
    }

    fn filter_for(&self, login: &str) -> String {
        self.cfg.filter.replace("{login}", &ldap3::ldap_escape(login))
    }

    async fn ask(&self, login: &str, password: &str) -> Result<Option<Person>, Failed> {
        let mut ldap = self.open().await?;
        let found = self
            .search(&mut ldap, &self.filter_for(login), ATTRIBUTES, 2)
            .await?
            .ok_or(("base_dn", "refused"))?;
        // Two entries for one name: nobody is chosen for them.
        let [entry] = found.as_slice() else {
            let _ = ldap.unbind().await;
            return Ok(None);
        };
        // Asked before the password: people may often not read the groups themselves.
        let groups = match entry.values.get("memberof") {
            Some(groups) => Some(groups.clone()),
            None => self.groups_with(&mut ldap, entry).await?,
        };
        let said = ldap
            .with_timeout(STEP)
            .simple_bind(&entry.dn, password)
            .await
            .map_err(|_| ("url", "unreachable"))?;
        let _ = ldap.unbind().await;
        if said.rc != 0 {
            return Ok(None);
        }
        Ok(Some(Person {
            issuer: self.issuer(),
            subject: STABLE
                .iter()
                .find_map(|n| entry.one(n))
                .map_or_else(|| entry.dn.to_lowercase(), str::to_lowercase),
            email: entry.email(),
            // The directory is the company's own word on who has which address.
            email_verified: true,
            name: entry.text("displayname").or_else(|| entry.text("cn")),
            given_name: entry.text("givenname"),
            family_name: entry.text("sn"),
            locale: entry.text("preferredlanguage"),
            groups,
        }))
    }

    /// The groups that name somebody, for a directory whose entries do not name their groups.
    async fn groups_with(&self, ldap: &mut Ldap, entry: &Entry) -> Result<Option<Vec<String>>, Failed> {
        let dn = ldap3::ldap_escape(entry.dn.as_str());
        let mut filter = format!("(|(member={dn})(uniqueMember={dn})");
        if let Some(uid) = entry.one("uid") {
            filter.push_str(&format!("(memberUid={})", ldap3::ldap_escape(uid)));
        }
        filter.push(')');
        let found = self.search(ldap, &filter, &["cn"], 1000).await?;
        Ok(found.map(|all| all.into_iter().map(|g| g.dn).collect()))
    }

    /// Who this is, or `None` when the directory does not know them or refuses their password.
    pub async fn who(&self, login: &str, password: &str) -> Result<Option<Person>, Error> {
        let login = login.trim();
        if login.is_empty() || login.len() > MOST_TYPED || login.chars().any(char::is_control) {
            return Ok(None);
        }
        if password.is_empty() || password.len() > MOST_PASSWORD {
            return Ok(None);
        }
        match guarded(self.ask(login, password)).await {
            Ok(person) => Ok(person),
            Err((field, code)) => {
                tracing::warn!(target: "bragnan::ldap", field, code, "a sign-in could not be asked of the directory");
                Err(unreachable())
            }
        }
    }

    /// Before an administrator's settings are saved: the directory answers, lets the account that looks people up
    /// in, and has the place where people are.
    pub async fn check(&self) -> Result<(), Error> {
        guarded(async {
            let mut ldap = self.open().await?;
            let base = ldap
                .with_timeout(STEP)
                .search(&self.cfg.base_dn, Scope::Base, "(objectClass=*)", ["objectClass"])
                .await
                .map_err(|_| ("url", "unreachable"))?;
            if base.1.rc != 0 {
                return Err(("base_dn", "refused"));
            }
            self.search(&mut ldap, &self.filter_for("bragnan-settings-check"), &["cn"], 2)
                .await?
                .ok_or(("filter", "refused"))?;
            let _ = ldap.unbind().await;
            Ok(())
        })
        .await
        .map_err(|(field, code)| Error::field(field, code))
    }
}

async fn guarded<T>(work: impl Future<Output = Result<T, Failed>>) -> Result<T, Failed> {
    tokio::time::timeout(WHOLE, work)
        .await
        .unwrap_or(Err(("url", "unreachable")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn directory() -> Directory {
        Directory::new(LdapConfig {
            host: "Directory.example.org".into(),
            port: 636,
            security: LdapSecurity::Tls,
            bind: None,
            base_dn: "dc=example,dc=org".into(),
            filter: bragnan_core::config::LDAP_FILTER.into(),
            ca_certificate: None,
            name: "LDAP".into(),
            link_by_email: false,
            create_accounts: false,
        })
    }

    #[test]
    fn what_is_typed_never_changes_the_question() {
        let asked = directory().filter_for("*)(uid=admin");
        assert_eq!(asked.matches("(uid=").count(), 1, "{asked}");
        assert!(!asked.contains('*'), "{asked}");
    }

    #[tokio::test]
    async fn an_empty_password_is_never_sent() {
        // Nothing listens there: an attempt to ask would be an error.
        let d = directory();
        assert!(d.who("ada", "").await.unwrap().is_none());
        assert!(d.who("  ", "secret").await.unwrap().is_none());
    }

    #[test]
    fn an_entry_is_known_by_what_never_changes() {
        let entry = |attrs: &[(&str, &str)], bin: &[(&str, &[u8])]| {
            Entry::new(SearchEntry {
                dn: "uid=Ada,dc=example,dc=org".into(),
                attrs: attrs
                    .iter()
                    .map(|(k, v)| ((*k).into(), vec![(*v).into()]))
                    .collect(),
                bin_attrs: bin.iter().map(|(k, v)| ((*k).into(), vec![v.to_vec()])).collect(),
            })
        };
        let text = entry(&[("objectGUID", "abcdefghijklmnop")], &[]);
        let bytes = entry(&[], &[("objectGUID", b"abcdefghijklmnop")]);
        assert_eq!(text.one("objectguid"), bytes.one("objectguid"));
        let mail = entry(
            &[
                ("mail", "not an address"),
                ("userPrincipalName", "Ada@Example.org"),
            ],
            &[],
        );
        assert_eq!(mail.email().as_deref(), Some("ada@example.org"));
    }

    #[test]
    fn a_certificate_survives_its_line_ends() {
        let pem = "-----BEGIN CERTIFICATE-----\nYWJj\nZGVm\n-----END CERTIFICATE-----\n";
        for text in [
            pem.to_owned(),
            pem.replace('\n', "\r\n"),
            pem.replace("\nYWJj\nZGVm\n", " YWJj ZGVm "),
            pem.replace('\n', "\\n"),
        ] {
            assert_eq!(certificates(&text).unwrap(), [b"abcdef".to_vec()], "{text}");
        }
        assert_eq!(certificates(&pem.repeat(2)).unwrap().len(), 2);
        assert!(certificates("ldaps").is_none() && certificates("-----BEGIN CERTIFICATE-----x").is_none());
    }
}
