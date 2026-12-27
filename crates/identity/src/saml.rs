//! Sign-in with a SAML 2.0 provider (ADR-0208).
//!
//! The browser goes to the provider with a request, and comes back with an answer signed by it: signature (never
//! with SHA-1), audience, recipient, dates and the request it answers are checked by `samael`. Each request is
//! single use, lasts ten minutes and is tied to the browser that started it. The answer comes from the page of
//! another site, without the cookie that says which browser this is: what it says waits under a ticket, and only
//! the browser with the cookie can take it. An answer nobody asked for is refused.

use std::time::{Duration, Instant};

use bragnan_core::config::{SamlConfig, SamlMetadata};
use bragnan_core::redact::Secret;
use bragnan_core::{Error, token};
use bragnan_db::{Db, Scope, db_err};
use samael::{
    Binding, EntityDescriptor, ExpectedRequest, ServiceProvider, SignedDuration, SpError, ToXmlDocument,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::directory::{self, Completed, Person, Rules, Way, refused};
use crate::session::{SessionKind, SessionMeta, SessionTtls};
use crate::validate;

const STATE_PREFIX: &str = "bgl_";
const TICKET_PREFIX: &str = "bgm_";
const ATTEMPT_TTL: time::Duration = time::Duration::minutes(10);
const METADATA_TTL: Duration = Duration::from_secs(3600);
/// A signature by unknown keys reads the metadata again at most this often.
const REFRESH_MIN: Duration = Duration::from_secs(60);
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_METADATA: usize = 1024 * 1024;

/// The attributes the usual providers write each thing in: their whole names, and the short ones.
const EMAIL: &[&str] = &[
    "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress",
    "urn:oid:0.9.2342.19200300.100.1.3",
    "mail",
    "email",
    "emailaddress",
    "user.email",
];
const GIVEN: &[&str] = &[
    "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/givenname",
    "urn:oid:2.5.4.42",
    "givenname",
    "firstname",
    "first_name",
    "user.firstname",
];
const FAMILY: &[&str] = &[
    "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/surname",
    "urn:oid:2.5.4.4",
    "surname",
    "sn",
    "lastname",
    "last_name",
    "user.lastname",
];
const NAME: &[&str] = &[
    "http://schemas.microsoft.com/identity/claims/displayname",
    "urn:oid:2.16.840.1.113730.3.1.241",
    "displayname",
    "name",
    "urn:oid:2.5.4.3",
    "cn",
];
const GROUPS: &[&str] = &[
    "http://schemas.microsoft.com/ws/2008/06/identity/claims/groups",
    "http://schemas.xmlsoap.org/claims/group",
    "http://schemas.microsoft.com/ws/2008/06/identity/claims/role",
    "urn:oid:1.3.6.1.4.1.5923.1.5.1.1",
    "groups",
    "group",
    "memberof",
    "roles",
    "role",
];
/// Sent instead of the groups when somebody is in too many of them.
const TOO_MANY_GROUPS: &str = "http://schemas.microsoft.com/claims/groups.link";
/// What never changes for a person, when the provider makes up a new identifier at each sign-in.
const STABLE: &[&str] = &[
    "http://schemas.microsoft.com/identity/claims/objectidentifier",
    "urn:oasis:names:tc:SAML:attribute:subject-id",
    "urn:oasis:names:tc:SAML:attribute:pairwise-id",
    "urn:oid:1.3.6.1.4.1.5923.1.1.1.6",
    "urn:oid:0.9.2342.19200300.100.1.1",
    "uid",
];
const TRANSIENT: &str = "urn:oasis:names:tc:SAML:2.0:nameid-format:transient";

struct Cached {
    sp: ServiceProvider,
    at: Instant,
}

/// The configured provider, with its metadata cached.
pub struct Provider {
    cfg: SamlConfig,
    entity_id: String,
    acs_url: String,
    /// Plain http:// is accepted for a sign-in page outside production (tests).
    allow_http: bool,
    cache: tokio::sync::Mutex<Option<Cached>>,
}

pub struct Started {
    /// Where to send the browser.
    pub url: String,
    /// Value of the binding cookie to set on the browser.
    pub binding: Secret<String>,
}

/// The field of the setting to look at, and what is wrong with it.
type Failed = (&'static str, &'static str);

fn wrong(what: impl std::fmt::Display) -> Error {
    tracing::warn!(target: "bragnan::saml", "{what}");
    refused()
}

/// Where this instance describes itself, which is also its name for a provider.
pub const METADATA_PATH: &str = "/api/v1/auth/saml/metadata";
/// Where a provider sends its answers.
pub const ANSWER_PATH: &str = "/api/v1/auth/saml/acs";

fn builder(entity_id: &str, acs_url: &str) -> samael::ServiceProviderBuilder {
    samael::ServiceProviderBuilder::new(entity_id, acs_url)
        // Many providers read this file once, when they are set up.
        .metadata_valid_duration(SignedDuration::from_hours(24 * 3650))
}

/// What a provider asks for to be set up: who Bragnan is, and where its answers go. The same before anything
/// is known of the provider.
pub fn own_metadata(public_url: &str) -> Result<String, Error> {
    let base = public_url.trim_end_matches('/');
    builder(&format!("{base}{METADATA_PATH}"), &format!("{base}{ANSWER_PATH}"))
        .build_config()
        .map_err(wrong)?
        .metadata()
        .map_err(wrong)?
        .to_xml_document()
        .map_err(wrong)
}

impl Provider {
    pub fn new(cfg: SamlConfig, public_url: &str, production: bool) -> Self {
        let base = public_url.trim_end_matches('/');
        Self {
            cfg,
            entity_id: format!("{base}{METADATA_PATH}"),
            acs_url: format!("{base}{ANSWER_PATH}"),
            allow_http: !production,
            cache: tokio::sync::Mutex::new(None),
        }
    }

    pub fn name(&self) -> &str {
        &self.cfg.name
    }

    fn builder(&self) -> samael::ServiceProviderBuilder {
        builder(&self.entity_id, &self.acs_url)
    }

    async fn described(&self) -> Result<ServiceProvider, Failed> {
        let (field, xml) = match &self.cfg.metadata {
            SamlMetadata::Xml(xml) => ("metadata", xml.clone()),
            SamlMetadata::Url(url) => ("metadata_url", fetch(url).await?),
        };
        let sp = EntityDescriptor::from_xml(&xml)
            .map_err(|e| e.to_string())
            .and_then(|d| self.builder().build_with_idp(d).map_err(|e| e.to_string()))
            .map_err(|e| {
                tracing::warn!(target: "bragnan::saml", "metadata of the provider refused: {e}");
                (field, "invalid")
            })?;
        self.sign_in_page(&sp).ok_or((field, "invalid"))?;
        Ok(sp)
    }

    /// Where the provider signs people in, when it is an address a browser may be sent to.
    fn sign_in_page(&self, sp: &ServiceProvider) -> Option<String> {
        let page = sp.idp_sso_url(Binding::HttpRedirect)?;
        let url = bragnan_net::validate_url(page).ok()?;
        (url.scheme() == "https" || self.allow_http).then(|| page.to_owned())
    }

    /// Read on first use and kept for an hour; `again` when it seems to have changed.
    async fn provider(&self, again: bool) -> Result<ServiceProvider, Error> {
        let mut cache = self.cache.lock().await;
        if let Some(c) = cache.as_ref()
            && c.at.elapsed() < if again { REFRESH_MIN } else { METADATA_TTL }
        {
            return Ok(c.sp.clone());
        }
        match self.described().await {
            Ok(sp) => {
                *cache = Some(Cached {
                    sp: sp.clone(),
                    at: Instant::now(),
                });
                Ok(sp)
            }
            // The page of the metadata is down: what was read before still counts, for the dates written in it,
            // which are checked at each use. It is asked again in a minute.
            Err((field, code)) => match cache.as_mut() {
                Some(c) => {
                    tracing::warn!(target: "bragnan::saml", field, code, "the metadata could not be read again");
                    c.at = Instant::now()
                        .checked_sub(METADATA_TTL.saturating_sub(REFRESH_MIN))
                        .unwrap_or(c.at);
                    Ok(c.sp.clone())
                }
                None => Err(wrong(format!("the metadata could not be read: {field} {code}"))),
            },
        }
    }

    /// Before an administrator's settings are saved: the metadata is there, and says where to sign in and with
    /// which key its answers are signed.
    pub async fn check(&self) -> Result<(), Error> {
        self.described()
            .await
            .map(|_| ())
            .map_err(|(field, code)| Error::field(field, code))
    }

    async fn verified(&self, answer: &str, request: &str) -> Result<Person, Error> {
        let sp = self.provider(false).await?;
        let expected = ExpectedRequest::One(request);
        let said = match sp.parse_post_response(answer, expected) {
            // Its keys may have changed since.
            Err(SpError::SignatureValidation(_)) if matches!(self.cfg.metadata, SamlMetadata::Url(_)) => {
                self.provider(true).await?.parse_post_response(answer, expected)
            }
            other => other,
        }
        .map_err(|e| wrong(format!("answer refused: {e}")))?;
        let attributes: Vec<Said> = said
            .attributes()
            .map(|a| Said {
                names: [Some(a.name.as_str()), a.friendly_name.as_deref()]
                    .map(|n| n.map(|n| n.trim().to_lowercase())),
                values: said.attribute_values(&a.name).map(str::to_owned).collect(),
            })
            .collect();
        person_of(
            sp.idp_entity_id(),
            said.subject_name_id(),
            said.subject_name_id_format(),
            &attributes,
        )
        .ok_or_else(|| wrong("the answer names nobody in a way that stays the same"))
    }
}

async fn fetch(raw: &str) -> Result<String, Failed> {
    let unreachable = ("metadata_url", "unreachable");
    let url = bragnan_net::validate_url(raw).map_err(|_| ("metadata_url", "invalid"))?;
    let client = bragnan_net::client_for(&url, bragnan_net::Policy::AllowPrivate, HTTP_TIMEOUT)
        .await
        .map_err(|_| unreachable)?;
    let mut res = client
        .get(url)
        .send()
        .await
        .ok()
        .filter(|r| r.status().is_success())
        .ok_or(unreachable)?;
    let mut body = Vec::new();
    while let Some(part) = res.chunk().await.map_err(|_| unreachable)? {
        body.extend_from_slice(&part);
        if body.len() > MAX_METADATA {
            return Err(("metadata_url", "invalid"));
        }
    }
    String::from_utf8(body).map_err(|_| ("metadata_url", "invalid"))
}

/// An attribute of an answer, under its name and its friendly name, in lower case.
struct Said {
    names: [Option<String>; 2],
    values: Vec<String>,
}

fn person_of(issuer: &str, name_id: Option<&str>, format: Option<&str>, said: &[Said]) -> Option<Person> {
    let all = |wanted: &[&str]| -> Option<&Said> {
        wanted.iter().find_map(|w| {
            let w = w.to_lowercase();
            said.iter().find(|a| a.names.iter().flatten().any(|n| *n == w))
        })
    };
    let one = |wanted: &[&str]| -> Option<String> {
        all(wanted)?
            .values
            .iter()
            .map(|v| v.trim())
            .find(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let name_id = name_id.map(str::trim).filter(|n| !n.is_empty());
    let subject = match name_id {
        Some(n) if format != Some(TRANSIENT) => n.to_owned(),
        _ => one(STABLE)?,
    };
    if subject.chars().count() > 255 {
        return None;
    }
    let email = one(EMAIL)
        .or_else(|| name_id.map(str::to_owned))
        .and_then(|e| validate::email(&e).ok());
    let groups = match all(GROUPS) {
        Some(g) => Some(g.values.clone()),
        None if all(&[TOO_MANY_GROUPS]).is_some() => None,
        // Most providers say nothing of the groups of somebody who is in none any more.
        None => Some(vec![]),
    };
    Some(Person {
        issuer: issuer.to_owned(),
        subject,
        email,
        // The provider is the company's own word on who has which address.
        email_verified: true,
        name: one(NAME),
        given_name: one(GIVEN),
        family_name: one(FAMILY),
        locale: None,
        groups,
    })
}

/// Starts a sign-in (`link_to` empty) or links the signed-in person's account (`link_to` set).
pub async fn begin(db: &Db, provider: &Provider, link_to: Option<Scope>) -> Result<Started, Error> {
    let sp = provider.provider(false).await?;
    let page = provider
        .sign_in_page(&sp)
        .ok_or_else(|| wrong("the provider has no sign-in page for this"))?;
    let request = sp.config().make_authn_request(&page).map_err(wrong)?;
    let state = token::issue(STATE_PREFIX);
    let binding = token::issue("");
    let url = sp
        .config()
        .redirect_authn_request(&request, state.plaintext.expose())
        .map_err(wrong)?;

    let mut tx = db.system().begin().await.map_err(db_err)?;
    sqlx::query("DELETE FROM saml_attempts WHERE expires_at < now() - interval '1 day'")
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
    sqlx::query(
        "INSERT INTO saml_attempts (id, state_hash, binding_hash, request_id, tenant_id, user_id, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(bragnan_core::ids::new_id())
    .bind(&state.hash)
    .bind(&binding.hash)
    .bind(&request.id)
    .bind(link_to.map(|s| s.tenant_id))
    .bind(link_to.map(|s| s.user_id))
    .bind(OffsetDateTime::now_utc() + ATTEMPT_TTL)
    .execute(&mut *tx)
    .await
    .map_err(db_err)?;
    tx.commit().await.map_err(db_err)?;
    Ok(Started {
        url,
        binding: binding.plaintext,
    })
}

/// Takes the answer of the provider, and gives the ticket the browser comes back with (system path).
pub async fn answered(
    db: &Db,
    provider: &Provider,
    state: &str,
    answer: &str,
) -> Result<Secret<String>, Error> {
    // Single use: the attempt is consumed before anything else, even if it then fails.
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "UPDATE saml_attempts SET answered_at = now()
          WHERE state_hash = $1 AND answered_at IS NULL AND expires_at > now() RETURNING id, request_id",
    )
    .bind(token::hash_token(state))
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    let (id, request) = row.ok_or_else(refused)?;
    let person = provider.verified(answer, &request).await?;
    let ticket = token::issue(TICKET_PREFIX);
    sqlx::query("UPDATE saml_attempts SET ticket_hash = $2, person = $3 WHERE id = $1")
        .bind(id)
        .bind(&ticket.hash)
        .bind(sqlx::types::Json(&person))
        .execute(db.system())
        .await
        .map_err(db_err)?;
    Ok(ticket.plaintext)
}

type Waiting = (Vec<u8>, sqlx::types::Json<Person>, Option<Uuid>, Option<Uuid>);

/// Finishes a sign-in in the browser that started it (system path).
pub async fn finish(
    db: &Db,
    provider: &Provider,
    ticket: &str,
    binding: Option<&str>,
    ttls: SessionTtls,
    meta: &SessionMeta,
) -> Result<Completed, Error> {
    // Read once, then gone, with what was said of the person.
    let row: Option<Waiting> = sqlx::query_as(
        "WITH taken AS (DELETE FROM saml_attempts WHERE ticket_hash = $1
                        RETURNING binding_hash, person, tenant_id, user_id, expires_at)
         SELECT binding_hash, person, tenant_id, user_id FROM taken WHERE expires_at > now()",
    )
    .bind(token::hash_token(ticket))
    .fetch_optional(db.system())
    .await
    .map_err(db_err)?;
    let (binding_hash, person, tenant, user) = row.ok_or_else(refused)?;
    if !binding.is_some_and(|b| token::ct_eq(&token::hash_token(b), &binding_hash)) {
        return Err(refused());
    }
    if let (Some(tenant), Some(user)) = (tenant, user) {
        directory::link(db, Way::Saml, tenant, user, &person, meta).await?;
        return Ok(Completed::Linked);
    }
    let rules = Rules {
        link_by_email: provider.cfg.link_by_email,
        create_accounts: provider.cfg.create_accounts,
        owner_subject: None,
    };
    directory::enter(db, Way::Saml, &rules, &person, SessionKind::Web, ttls, meta).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn said(name: &str, friendly: Option<&str>, values: &[&str]) -> Said {
        Said {
            names: [Some(name.to_lowercase()), friendly.map(str::to_lowercase)],
            values: values.iter().map(|v| (*v).to_owned()).collect(),
        }
    }

    #[test]
    fn each_provider_writes_the_same_things_its_own_way() {
        let account = "http://schemas.xmlsoap.org/ws/2005/05/identity/claims/name";
        let entra = [
            said(EMAIL[0], None, &["Ada@Example.org"]),
            said(account, None, &["ada@corp"]),
            said(GIVEN[0], None, &["Ada"]),
            said(FAMILY[0], None, &["Lovelace"]),
            said(GROUPS[0], None, &["1f2e", "3d4c"]),
        ];
        let p = person_of("https://sts", Some("ada@corp"), None, &entra).unwrap();
        assert_eq!(p.email.as_deref(), Some("ada@example.org"));
        assert_eq!(p.given_name.as_deref(), Some("Ada"));
        assert_eq!(p.family_name.as_deref(), Some("Lovelace"));
        // `claims/name` is the name of an account there, not the one of a person.
        assert_eq!(p.name, None);
        assert_eq!(p.groups.unwrap(), ["1f2e", "3d4c"]);

        let friendly = [
            said("urn:oid:x", Some("mail"), &["bob@example.org"]),
            said("cn", None, &["Bob"]),
        ];
        let p = person_of("https://idp", Some("b-1"), None, &friendly).unwrap();
        assert_eq!(p.subject, "b-1");
        assert_eq!(p.email.as_deref(), Some("bob@example.org"));
        assert_eq!(p.name.as_deref(), Some("Bob"));
    }

    #[test]
    fn somebody_is_only_known_by_what_stays_the_same() {
        assert!(person_of("i", Some("_a1b2"), Some(TRANSIENT), &[]).is_none());
        assert!(person_of("i", Some("  "), None, &[]).is_none());
        assert!(person_of("i", None, None, &[]).is_none());
        let uid = [said("uid", None, &["ada"])];
        let p = person_of("i", Some("_a1b2"), Some(TRANSIENT), &uid).unwrap();
        assert_eq!(p.subject, "ada");
        assert!(person_of("i", Some(&"s".repeat(256)), None, &[]).is_none());
    }

    #[test]
    fn leaving_every_group_is_not_the_same_as_being_in_too_many() {
        let groups = |said: &[Said]| person_of("i", Some("a"), None, said).unwrap().groups;
        assert_eq!(groups(&[]), Some(vec![]));
        assert_eq!(
            groups(&[super::tests::said(TOO_MANY_GROUPS, None, &["https://graph"])]),
            None
        );
    }
}
