//! Pairing this computer (ADR-0033, as the phone does it): the instance proves its key by its signed
//! document before the code is sent, and the code becomes a session of this device.

use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use aws_lc_rs::{digest, rand, signature};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::Program;
use crate::http::{SHORT, whole};
use crate::store::Session;

/// Why a computer is not paired, for a program that says it in the person's language. The sentence is for
/// the terminal, which speaks English.
#[derive(Debug)]
pub struct Trouble {
    pub kind: Kind,
    said: String,
    cause: Option<anyhow::Error>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What was typed is not an address.
    Address,
    /// `http://` elsewhere than on this computer.
    Insecure,
    Unreachable,
    NotBragnan,
    /// Another key than the one of the instance.
    Impostor,
    /// Used, too old, or never made.
    Code,
    TooMany,
    /// A code for another kind of device.
    OtherKind,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

impl std::error::Error for Trouble {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause.as_ref().map(AsRef::as_ref)
    }
}

fn trouble(kind: Kind, said: impl Into<String>) -> anyhow::Error {
    Trouble {
        kind,
        said: said.into(),
        cause: None,
    }
    .into()
}

/// The same, with what made it happen.
fn because(kind: Kind, said: impl Into<String>, cause: impl Into<anyhow::Error>) -> anyhow::Error {
    Trouble {
        kind,
        said: said.into(),
        cause: Some(cause.into()),
    }
    .into()
}

/// The kind of an error of this module.
pub fn kind_of(e: &anyhow::Error) -> Option<Kind> {
    e.downcast_ref::<Trouble>().map(|t| t.kind)
}

/// What the pairing screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub code: String,
    /// Absent when the address and the code were typed by hand: the person compares it.
    pub fingerprint: Option<String>,
}

/// `bragnan://pair?url=…&code=…&fp=…`
pub fn read_link(text: &str) -> Option<Link> {
    let link = Url::parse(text.trim()).ok()?;
    if link.scheme() != "bragnan" || link.host_str() != Some("pair") {
        return None;
    }
    let part = |name: &str| {
        link.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    };
    let (url, code, fingerprint) = (part("url")?, part("code")?, part("fp")?);
    (code.starts_with("bgp_") && fingerprint.starts_with("SHA256:")).then_some(Link {
        url,
        code,
        fingerprint: Some(fingerprint),
    })
}

/// Where an instance says who it is.
const DISCOVERY: &str = "/.well-known/bragnan";
/// It is a few lines.
const LONGEST: Duration = Duration::from_secs(20);

/// The address without its end, HTTPS unless it is this same computer, where a Bragnan answers in HTTP.
pub fn address(raw: &str) -> Result<String> {
    let raw = raw.trim();
    let whole = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    };
    let not_one = || trouble(Kind::Address, "this is not an address");
    let mut url = Url::parse(&whole).map_err(|_| not_one())?;
    let here = match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => return Err(not_one()),
    };
    if here && whole != raw {
        url.set_scheme("http").map_err(|()| not_one())?;
    }
    // A link of a program, not the address of a site.
    if !matches!(url.scheme(), "http" | "https") {
        return Err(not_one());
    }
    if url.scheme() != "https" && !(url.scheme() == "http" && here) {
        return Err(trouble(
            Kind::Insecure,
            "the address must start with https://: this computer would send its keys in clear",
        ));
    }
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(trouble(
            Kind::Address,
            "give the address alone, such as https://bragnan.example.org",
        ));
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

#[derive(Debug, Clone, Deserialize)]
pub struct Discovery {
    protocol: String,
    pub instance_id: String,
    public_key: String,
    pub fingerprint: String,
    /// The main address of the instance, which another domain may have become (ADR-0265).
    #[serde(default)]
    url: Option<String>,
}

impl Discovery {
    /// The raw Ed25519 key that proved it.
    pub fn key(&self) -> Result<Vec<u8>> {
        URL_SAFE_NO_PAD
            .decode(&self.public_key)
            .context("the server's answer cannot be read")
    }
}

/// The document, once it is proven to come from the holder of the key it names, which must be `pinned`
/// when that is known.
pub fn verify(signed: &Value, pinned: Option<&str>) -> Result<Discovery> {
    let other = || trouble(Kind::NotBragnan, "this is not a Bragnan");
    let part = |name: &str| signed[name].as_str().ok_or_else(other);
    let (document, proof) = (part("document")?, part("signature")?);
    let read: Discovery = serde_json::from_str(document).map_err(|_| other())?;
    if read.protocol != "bragnan/1" {
        return Err(trouble(
            Kind::NotBragnan,
            "this is not a Bragnan this program knows",
        ));
    }
    let key = URL_SAFE_NO_PAD.decode(&read.public_key).map_err(|_| other())?;
    let print = digest::digest(&digest::SHA256, &key);
    if read.fingerprint != format!("SHA256:{}", URL_SAFE_NO_PAD.encode(print))
        || pinned.is_some_and(|p| p != read.fingerprint)
    {
        return Err(trouble(
            Kind::Impostor,
            "another server answered in the place of yours. Nothing was sent to it",
        ));
    }
    let proof = URL_SAFE_NO_PAD.decode(proof).map_err(|_| other())?;
    signature::UnparsedPublicKey::new(&signature::ED25519, &key)
        .verify(document.as_bytes(), &proof)
        .map_err(|_| {
            trouble(
                Kind::Impostor,
                "the server could not prove who it is. Nothing was sent to it",
            )
        })?;
    Ok(read)
}

pub async fn inspect(http: &reqwest::Client, url: &str, pinned: Option<&str>) -> Result<Discovery> {
    let answer = http
        .get(format!("{url}{DISCOVERY}"))
        .timeout(LONGEST)
        .send()
        .await
        .map_err(|e| because(Kind::Unreachable, format!("{url} does not answer"), e))?;
    let other = || trouble(Kind::NotBragnan, format!("{url} is not a Bragnan"));
    if !answer.status().is_success() {
        return Err(other());
    }
    let signed = whole(answer, SHORT).await.map_err(|_| other())?;
    let signed: Value = serde_json::from_slice(&signed).map_err(|_| other())?;
    verify(&signed, pinned)
}

/// Where the instance is now, when it is no longer at `url`. Followed only when both addresses prove the key this
/// computer was paired with: nobody else can send it, with its tokens, anywhere.
pub async fn moved(http: &reqwest::Client, url: &str, pinned: &str) -> Option<String> {
    let mut at = url.to_owned();
    let mut found = inspect(http, &at, Some(pinned)).await;
    if found.as_ref().err().and_then(kind_of) == Some(Kind::NotBragnan) {
        // A server in front may send everything of a former address to the new one.
        let sent = http
            .get(format!("{at}{DISCOVERY}"))
            .timeout(LONGEST)
            .send()
            .await
            .ok()?;
        if !sent.status().is_redirection() {
            return None;
        }
        let to = sent.headers().get(reqwest::header::LOCATION)?.to_str().ok()?;
        at = address(to.strip_suffix(DISCOVERY)?).ok()?;
        found = inspect(http, &at, Some(pinned)).await;
    }
    let says = address(found.ok()?.url.as_deref()?).ok()?;
    // A Bragnan of this same computer stays there, whatever its public address is.
    if says == url || (url.starts_with("http://") && !says.starts_with("http://")) {
        return None;
    }
    if says != at {
        inspect(http, &says, Some(pinned)).await.ok()?;
    }
    Some(says)
}

/// A secret of this program, and the hash of it that is given with the request for a code: the code is
/// then worth nothing without the secret (ADR-0143).
pub fn secret() -> Result<(String, String)> {
    let mut bytes = [0_u8; 32];
    rand::fill(&mut bytes).map_err(|_| anyhow!("this computer gives no random numbers"))?;
    let verifier = URL_SAFE_NO_PAD.encode(bytes);
    let challenge = URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
    Ok((verifier, challenge))
}

/// Trades the code for this device's session. `verifier`: the secret whose hash was given when the code
/// was made, when this program asked for it.
pub async fn redeem(
    http: &reqwest::Client,
    url: &str,
    code: &str,
    verifier: Option<&str>,
    device: &str,
    who: &Discovery,
    program: &Program,
) -> Result<Session> {
    let mut asked = json!({ "code": code.trim(), "device_name": device });
    // Said only when there is one: an instance of before does not know it.
    if let Some(verifier) = verifier {
        asked["verifier"] = verifier.into();
    }
    let answer = http
        .post(format!("{url}/api/v1/auth/pair"))
        .json(&asked)
        .send()
        .await
        .map_err(|e| because(Kind::Unreachable, format!("{url} does not answer"), e))?;
    match answer.status().as_u16() {
        200 => {}
        429 => {
            return Err(trouble(Kind::TooMany, "too many attempts: wait a few minutes"));
        }
        500.. => {
            return Err(trouble(
                Kind::Unreachable,
                format!("{url} answered {}", answer.status()),
            ));
        }
        _ => {
            return Err(trouble(
                Kind::Code,
                "this code is not accepted: it works once, for ten minutes. Create a new one",
            ));
        }
    }
    let got: Value = serde_json::from_slice(&whole(answer, SHORT).await?)?;
    let part = |name: &str| {
        got[name]
            .as_str()
            .map(str::to_owned)
            .context("the server's answer cannot be read")
    };
    if part("fingerprint")? != who.fingerprint || part("instance_id")? != who.instance_id {
        return Err(trouble(
            Kind::Impostor,
            "another server answered in the place of yours",
        ));
    }
    if part("kind")? != program.kind {
        return Err(trouble(Kind::OtherKind, program.other_kind));
    }
    Ok(Session {
        url: url.to_owned(),
        instance_id: who.instance_id.clone(),
        fingerprint: who.fingerprint.clone(),
        // An instance of before does not say it.
        id: part("id").ok(),
        token: part("token")?,
        expires_at: part("expires_at")?,
        refresh_token: part("refresh_token")?,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    // cspell:ignore aabc
    use super::*;
    use aws_lc_rs::signature::KeyPair as _;

    /// A signed document, as an instance gives it, and its fingerprint.
    fn signed() -> (Value, String) {
        let key = signature::Ed25519KeyPair::generate().unwrap();
        let public = key.public_key().as_ref();
        let print = digest::digest(&digest::SHA256, public);
        let fingerprint = format!("SHA256:{}", URL_SAFE_NO_PAD.encode(print));
        let document = json!({ "protocol": "bragnan/1", "instance_id": "an-instance", "url": "x",
            "public_key": URL_SAFE_NO_PAD.encode(public), "fingerprint": fingerprint })
        .to_string();
        let proof = URL_SAFE_NO_PAD.encode(key.sign(document.as_bytes()));
        (json!({ "document": document, "signature": proof }), fingerprint)
    }

    #[test]
    fn only_the_holder_of_the_key_is_trusted() {
        let (mut doc, print) = signed();
        assert_eq!(verify(&doc, Some(&print)).unwrap().fingerprint, print);
        assert!(verify(&doc, None).is_ok());
        let (_, other) = signed();
        let e = verify(&doc, Some(&other)).unwrap_err();
        assert_eq!(kind_of(&e), Some(Kind::Impostor));
        let changed = doc["document"]
            .as_str()
            .unwrap()
            .replace("an-instance", "another");
        doc["document"] = changed.into();
        assert!(verify(&doc, Some(&print)).is_err());
    }

    #[test]
    fn a_link_is_read_whole_or_not_at_all() {
        let link =
            read_link("bragnan://pair?url=https%3A%2F%2Fa.example&code=bgp_x&fp=SHA256%3Aabc\n").unwrap();
        assert_eq!(
            (link.url.as_str(), link.code.as_str()),
            ("https://a.example", "bgp_x")
        );
        assert_eq!(link.fingerprint.as_deref(), Some("SHA256:abc"));
        assert_eq!(read_link("bragnan://pair?url=https://a.example&code=bgp_x"), None);
        assert_eq!(read_link("https://a.example"), None);
    }

    #[test]
    fn a_secret_is_new_each_time_and_its_hash_is_what_the_instance_computes() {
        let (one, two) = (secret().unwrap(), secret().unwrap());
        assert_ne!(one.0, two.0);
        let hash = digest::digest(&digest::SHA256, one.0.as_bytes());
        assert_eq!(one.1, URL_SAFE_NO_PAD.encode(hash));
        assert_eq!(one.1.len(), 43);
    }

    #[test]
    fn keys_are_never_sent_in_clear() {
        assert_eq!(
            address("bragnan.example.org/").unwrap(),
            "https://bragnan.example.org"
        );
        assert_eq!(address("http://localhost:3000").unwrap(), "http://localhost:3000");
        assert_eq!(address("localhost:3000").unwrap(), "http://localhost:3000");
        assert_eq!(address("https://localhost").unwrap(), "https://localhost");
        assert_eq!(
            address("http://127.0.0.1:8080/").unwrap(),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            kind_of(&address("http://bragnan.example.org").unwrap_err()),
            Some(Kind::Insecure)
        );
        // Half of a link to pair is not told to start with https://.
        assert_eq!(
            kind_of(&address("bragnan://pair?url=https%3A%2F%2Fa.example").unwrap_err()),
            Some(Kind::Address)
        );
        for no in [
            "http://bragnan.example.org",
            "https://a.example/#x",
            "ftp://a",
            "https://me:pw@a.example",
            "https://a.example?x=1",
            "",
        ] {
            assert!(address(no).is_err(), "{no}");
        }
    }
}
