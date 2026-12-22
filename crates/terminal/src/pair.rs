//! Pairing this computer (ADR-0033, as the phone does it): the instance proves its key by its signed
//! document before the code is sent, and the code becomes a session of this device.

use anyhow::{Context as _, Result, bail, ensure};
use aws_lc_rs::{digest, signature};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::store::Session;

/// What the pairing screen shows.
#[derive(Debug, PartialEq, Eq)]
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

/// The address without its end, HTTPS unless it is this same computer.
pub fn address(raw: &str) -> Result<String> {
    let raw = raw.trim();
    let whole = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    };
    let url = Url::parse(&whole).context("this is not an address")?;
    let here = match url.host() {
        Some(url::Host::Domain(name)) => name == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => bail!("this is not an address"),
    };
    ensure!(
        url.scheme() == "https" || url.scheme() == "http" && here,
        "the address must start with https://: this computer would send its keys in clear"
    );
    ensure!(
        url.username().is_empty() && url.password().is_none() && url.query().is_none(),
        "give the address alone, such as https://bragnan.example.org"
    );
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

#[derive(Debug, Deserialize)]
pub struct Discovery {
    protocol: String,
    pub instance_id: String,
    public_key: String,
    pub fingerprint: String,
}

/// The document, once it is proven to come from the holder of the key it names, which must be `pinned`
/// when that is known.
pub fn verify(signed: &Value, pinned: Option<&str>) -> Result<Discovery> {
    let part = |name: &str| signed[name].as_str().context("this is not a Bragnan");
    let (document, proof) = (part("document")?, part("signature")?);
    let read: Discovery = serde_json::from_str(document).context("this is not a Bragnan")?;
    ensure!(
        read.protocol == "bragnan/1",
        "this is not a Bragnan this program knows"
    );
    let key = URL_SAFE_NO_PAD
        .decode(&read.public_key)
        .context("the key cannot be read")?;
    let print = digest::digest(&digest::SHA256, &key);
    ensure!(
        read.fingerprint == format!("SHA256:{}", URL_SAFE_NO_PAD.encode(print))
            && pinned.is_none_or(|p| p == read.fingerprint),
        "another server answered in the place of yours. Nothing was sent to it"
    );
    let proof = URL_SAFE_NO_PAD
        .decode(proof)
        .context("the signature cannot be read")?;
    signature::UnparsedPublicKey::new(&signature::ED25519, &key)
        .verify(document.as_bytes(), &proof)
        .ok()
        .context("the server could not prove who it is. Nothing was sent to it")?;
    Ok(read)
}

pub async fn inspect(http: &reqwest::Client, url: &str, pinned: Option<&str>) -> Result<Discovery> {
    let answer = http
        .get(format!("{url}/.well-known/bragnan"))
        .send()
        .await
        .with_context(|| format!("{url} does not answer"))?;
    ensure!(answer.status().is_success(), "{url} is not a Bragnan");
    let signed: Value = answer
        .json()
        .await
        .with_context(|| format!("{url} is not a Bragnan"))?;
    verify(&signed, pinned)
}

/// Trades the code for this device's session.
pub async fn redeem(
    http: &reqwest::Client,
    url: &str,
    code: &str,
    device: &str,
    who: &Discovery,
) -> Result<Session> {
    let answer = http
        .post(format!("{url}/api/v1/auth/pair"))
        .json(&json!({ "code": code.trim(), "device_name": device }))
        .send()
        .await
        .with_context(|| format!("{url} does not answer"))?;
    match answer.status().as_u16() {
        200 => {}
        429 => bail!("too many attempts: wait a few minutes"),
        _ => bail!("this code is not accepted: it works once, for ten minutes. Create a new one"),
    }
    let got: Value = answer.json().await?;
    let part = |name: &str| {
        got[name]
            .as_str()
            .map(str::to_owned)
            .context("the server's answer cannot be read")
    };
    ensure!(
        part("fingerprint")? == who.fingerprint && part("instance_id")? == who.instance_id,
        "another server answered in the place of yours"
    );
    ensure!(
        part("kind")? == "cli",
        "this code is for another kind of device: choose “Terminal” when you create it"
    );
    Ok(Session {
        url: url.to_owned(),
        instance_id: who.instance_id.clone(),
        fingerprint: who.fingerprint.clone(),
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
        assert!(verify(&doc, Some(&other)).is_err());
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
    fn keys_are_never_sent_in_clear() {
        assert_eq!(
            address("bragnan.example.org/").unwrap(),
            "https://bragnan.example.org"
        );
        assert_eq!(address("http://localhost:3000").unwrap(), "http://localhost:3000");
        assert_eq!(
            address("http://127.0.0.1:8080/").unwrap(),
            "http://127.0.0.1:8080"
        );
        for no in [
            "http://bragnan.example.org",
            "ftp://a",
            "https://me:pw@a.example",
            "https://a.example?x=1",
            "",
        ] {
            assert!(address(no).is_err(), "{no}");
        }
    }
}
