//! One request to an API, with a key from the vault.
//!
//! The key is put in at the last moment, on the request only, and every form of it is removed from
//! what comes back. Redirects are never followed: a key goes to the address the person approved,
//! nowhere else.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_net::reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use bragnan_net::{Policy, Url, reqwest, way_out};
use bragnan_vault::broker;
use bragnan_vault::store::SecretKind;
use bragnan_ways_out::Refused;
use serde_json::{Map, Value};
use zeroize::Zeroizing;

use crate::Auth;

/// Headers nobody sets by hand: keys come from the vault, the rest from the connection itself.
const FORBIDDEN_HEADERS: [&str; 7] = [
    "authorization",
    "proxy-authorization",
    "cookie",
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// What was asked cannot be sent (words for the assistant).
    Invalid(String),
    /// The saved item does not fit the way this API is signed in to.
    Key(&'static str),
    NotAllowed,
    Unreachable,
    Timeout,
    /// The token exchange was refused.
    SignIn,
    /// The way out the person chose let nothing through (ADR-0137).
    WayOut(way_out::Failure),
}

/// Where calls may go besides the public internet, and by which way out.
#[derive(Debug, Clone, Copy, Default)]
pub struct Net<'a> {
    /// Origins an administrator allowed on private networks. They are always reached directly.
    pub private: &'a [String],
    pub out: Option<&'a way_out::Out>,
}

impl Failure {
    /// Stable code, for forms and the connection's state.
    pub fn code(&self) -> &'static str {
        match self {
            Failure::Invalid(_) => "invalid",
            Failure::Key(code) => code,
            Failure::NotAllowed => "not_allowed",
            Failure::Unreachable => "unreachable",
            Failure::Timeout => "timeout",
            Failure::SignIn => "unauthorized",
            Failure::WayOut(_) => "way_out",
        }
    }

    pub fn message(&self, host: &str) -> String {
        match self {
            Failure::Invalid(m) => m.clone(),
            Failure::Key("login_needed") => {
                "This API is signed in to with a user name and a password: choose a login in the vault."
                    .into()
            }
            Failure::Key("sign_in") => {
                "The person has not signed in to this API yet: they do it in My Bragnan → APIs.".into()
            }
            Failure::Key(_) => "The saved key cannot be sent to this API.".into(),
            Failure::NotAllowed => format!("The address of {host} is not allowed."),
            Failure::Unreachable => format!("{host} could not be reached."),
            Failure::Timeout => format!("{host} did not answer in time."),
            Failure::SignIn => format!("{host} refused the saved key."),
            Failure::WayOut(_) => {
                "The way out chosen for APIs let nothing through. Nothing was sent directly instead.".into()
            }
        }
    }
}

impl From<bragnan_net::NetError> for Failure {
    fn from(e: bragnan_net::NetError) -> Self {
        match e {
            bragnan_net::NetError::Forbidden | bragnan_net::NetError::HttpsRequired => Failure::NotAllowed,
            bragnan_net::NetError::Unresolvable | bragnan_net::NetError::Client => Failure::Unreachable,
            bragnan_net::NetError::WayOut(why) => Failure::WayOut(why),
            other => Failure::Invalid(other.to_string()),
        }
    }
}

pub(crate) fn send_failure(e: &reqwest::Error) -> Failure {
    if e.is_timeout() {
        Failure::Timeout
    } else {
        Failure::Unreachable
    }
}

/// The name of a header that can be set by hand.
pub fn header_name(name: &str) -> Result<HeaderName, Failure> {
    let lower = name.trim().to_ascii_lowercase();
    if FORBIDDEN_HEADERS.contains(&lower.as_str()) {
        return Err(Failure::Invalid(format!(
            "the {name} header cannot be set directly; keys come from the vault"
        )));
    }
    HeaderName::from_bytes(lower.as_bytes())
        .map_err(|_| Failure::Invalid(format!("invalid header name: {name}")))
}

/// The name of the header that carries the key: one of its own, `Authorization` or `Cookie`.
pub fn key_header(name: &str) -> Result<HeaderName, Failure> {
    let lower = name.trim().to_ascii_lowercase();
    if !matches!(lower.as_str(), "authorization" | "cookie") && FORBIDDEN_HEADERS.contains(&lower.as_str()) {
        return Err(Failure::Invalid("this header cannot carry a key".into()));
    }
    HeaderName::from_bytes(lower.as_bytes()).map_err(|_| Failure::Invalid("invalid header name".into()))
}

/// A key, opened for one call; wiped when dropped. It has no `Debug` on purpose.
pub struct Key {
    username: Option<Zeroizing<String>>,
    secret: Zeroizing<String>,
    /// Headers filled in from the vault, beside the key itself.
    headers: Vec<(HeaderName, Zeroizing<String>)>,
    /// Every value to remove from an answer.
    hidden: Vec<Zeroizing<String>>,
    /// The token of an account the person signed in to, which is sent as it is. Without it, an API that wants
    /// one gets nothing: the secret of an app never leaves in its place.
    signed_in: bool,
}

impl Key {
    pub fn new(username: Option<&str>, secret: &str) -> Self {
        let username = username
            .filter(|u| !u.is_empty())
            .map(|u| Zeroizing::new(u.to_owned()));
        Self {
            username,
            secret: Zeroizing::new(secret.to_owned()),
            headers: Vec::new(),
            hidden: vec![Zeroizing::new(secret.to_owned())],
            signed_in: false,
        }
    }

    /// The token of an account the person signed in to ([`crate::account`]).
    pub fn of_account(token: &str) -> Self {
        Self {
            signed_in: true,
            ..Self::new(None, token)
        }
    }

    pub(crate) fn is_signed_in(&self) -> bool {
        self.signed_in
    }

    /// The key an item of the vault holds: its user name, its secret and everything to hide.
    pub fn of(resolved: &broker::Resolved) -> Result<Self, Failure> {
        let secret = match resolved.kind {
            SecretKind::ApiKey => resolved.field("key"),
            SecretKind::Login => resolved.field("password"),
            _ => None,
        }
        .ok_or(Failure::Key("empty_key"))?;
        Ok(Self::with(resolved, secret))
    }

    /// The same, sending a field the person added to the item (ADR-0273): `which` is its id, or its name.
    pub fn of_field(resolved: &broker::Resolved, which: &str) -> Result<Self, Failure> {
        let secret = resolved.extra(which).ok_or(Failure::Key("no_key"))?;
        Ok(Self::with(resolved, secret))
    }

    fn with(resolved: &broker::Resolved, secret: &str) -> Self {
        let mut key = Self::new(resolved.field("username"), secret);
        if resolved.kind == SecretKind::Login && key.username.is_none() {
            // Some APIs take a login whose user name is empty.
            key.username = Some(Zeroizing::default());
        }
        key.hidden.extend(
            resolved
                .values()
                .into_iter()
                .map(|v| Zeroizing::new(v.to_owned())),
        );
        key
    }

    pub fn username(&self) -> Option<&str> {
        self.username.as_ref().map(|u| u.as_str())
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }

    /// Also hides `value` (a token obtained with this key).
    pub fn hide(&mut self, value: &str) {
        self.hidden.push(Zeroizing::new(value.to_owned()));
    }

    /// No key of its own, for an API that wants nothing but headers.
    pub fn none() -> Self {
        Self::new(None, "")
    }

    /// Also sends what `item` holds in this header, after `before`, and hides everything it hides.
    pub fn with_header(&mut self, name: &str, before: &str, item: Key) -> Result<(), Failure> {
        let value = Zeroizing::new(format!("{before}{}", item.secret()));
        self.headers.push((header_name(name)?, value));
        self.hidden.extend(item.hidden);
        Ok(())
    }

    /// Takes the headers of `other`, which it was exchanged for, and hides everything `other` hides.
    pub(crate) fn follow(&mut self, other: Key) {
        self.headers.extend(other.headers);
        self.hidden.extend(other.hidden);
    }

    /// Adds a value to the address and hides it as the address writes it, in case the API repeats
    /// the address.
    fn add_to_query(&mut self, url: &mut Url, name: &str, value: &str) {
        url.query_pairs_mut().append_pair(name, value);
        let sent = url
            .query()
            .and_then(|q| q.rsplit(['&', '=']).next())
            .unwrap_or_default()
            .to_owned();
        self.hide(value);
        self.hide(&sent);
    }

    /// `text` without the key, in any of its forms.
    pub fn redact(&self, text: &str) -> String {
        let values: Vec<&str> = self.hidden.iter().map(|v| v.as_str()).collect();
        broker::redact(text, &values)
    }

    /// Puts the key on a request. [`Auth::Oauth2`] is exchanged first (see [`crate::oauth2`]).
    pub fn apply(&mut self, auth: &Auth, url: &mut Url, headers: &mut HeaderMap) -> Result<(), Failure> {
        let sensitive = |v: &str| {
            let mut value = HeaderValue::from_str(v).map_err(|_| Failure::Key("not_a_header"))?;
            value.set_sensitive(true);
            Ok::<_, Failure>(value)
        };
        for (name, value) in &self.headers {
            headers.insert(name.clone(), sensitive(value)?);
        }
        match auth {
            Auth::None => {}
            Auth::Bearer => {
                let bearer = Zeroizing::new(format!("Bearer {}", self.secret()));
                headers.insert(AUTHORIZATION, sensitive(&bearer)?);
            }
            Auth::Basic { .. } => {
                let Some(user) = self.username() else {
                    return Err(Failure::Key("login_needed"));
                };
                let pair = Zeroizing::new(format!("{user}:{}", self.secret()));
                let encoded = Zeroizing::new(STANDARD.encode(pair.as_bytes()));
                headers.insert(AUTHORIZATION, sensitive(&format!("Basic {}", encoded.as_str()))?);
                self.hidden.extend([pair, encoded]);
            }
            Auth::Header { name, prefix } => {
                let value = Zeroizing::new(format!("{}{}", Auth::sent_prefix(prefix), self.secret()));
                headers.insert(key_header(name)?, sensitive(&value)?);
            }
            Auth::Query { name, username } => {
                if let Some(parameter) = username {
                    let Some(user) = self.username().map(str::to_owned) else {
                        return Err(Failure::Key("login_needed"));
                    };
                    self.add_to_query(url, parameter, &user);
                }
                let secret = self.secret.clone();
                self.add_to_query(url, name, &secret);
            }
            Auth::Oauth2 { .. } | Auth::Account { .. } => return Err(Failure::Key("not_exchanged")),
            // See `in_body`.
            Auth::Body { .. } => {}
        }
        Ok(())
    }

    /// `body` with the key at `pointer`, which whoever wrote the body left to it.
    fn in_body(&self, body: &[u8], pointer: &str) -> Result<Vec<u8>, Failure> {
        let invalid = |m: &str| Failure::Invalid(m.to_owned());
        let mut body: Value = serde_json::from_slice(body)
            .ok()
            .filter(Value::is_object)
            .ok_or_else(|| invalid("the body is one JSON object"))?;
        let mut at = &mut body;
        for name in pointer.split('/').skip(1) {
            let map = at
                .as_object_mut()
                .ok_or_else(|| invalid("the body has something else where the key goes"))?;
            at = map.entry(name).or_insert_with(|| Value::Object(Map::default()));
        }
        if at.as_object().is_none_or(|o| !o.is_empty()) {
            return Err(invalid("the key is added by itself, from the vault"));
        }
        *at = Value::String(self.secret().to_owned());
        serde_json::to_vec(&body).map_err(|_| invalid("the body cannot be written"))
    }
}

/// Where a call goes: `path` after the connection's address, and nowhere above or beside it.
pub fn address(base: &str, path: &str, query: Option<&Value>, auth: &Auth) -> Result<Url, Failure> {
    let invalid = |m: &str| Failure::Invalid(m.to_owned());
    let path = path.trim();
    if !path.is_empty() && !path.starts_with('/') {
        return Err(invalid(
            "path starts with / and comes after the connection's address",
        ));
    }
    if path.contains(['\\', '#']) || path.contains("//") {
        return Err(invalid("path is not valid"));
    }
    let parent = Url::parse(base).map_err(|_| invalid("the connection's address is not valid"))?;
    let mut url = bragnan_net::validate_url(&format!("{base}{path}")).map_err(Failure::from)?;
    let root = parent.path().trim_end_matches('/');
    let inside =
        url.path() == root || url.path() == parent.path() || url.path().starts_with(&format!("{root}/"));
    if url.origin() != parent.origin() || !inside {
        return Err(invalid("path leaves the connection's address"));
    }
    if let Some(query) = query {
        let Value::Object(map) = query else {
            return Err(invalid("query is an object of names and values"));
        };
        for (name, value) in map {
            let values = match value {
                Value::Array(items) => items.iter().collect::<Vec<_>>(),
                Value::Null => continue,
                one => vec![one],
            };
            for v in values {
                let text = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(_) | Value::Bool(_) => v.to_string(),
                    _ => return Err(invalid("a query value is a text, a number, true or false")),
                };
                url.query_pairs_mut().append_pair(name, &text);
            }
        }
    }
    if let Auth::Query { name, username } = auth
        && url
            .query_pairs()
            .any(|(k, _)| k == name.as_str() || Some(k.as_ref()) == username.as_deref())
    {
        return Err(invalid("the key is added by itself, from the vault"));
    }
    if url.as_str().len() > 8_000 {
        return Err(invalid("the address is too long"));
    }
    Ok(url)
}

/// A request ready to leave.
#[derive(Clone)]
pub struct Call {
    pub method: reqwest::Method,
    pub url: Url,
    pub policy: Policy,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    /// Most bytes read from the answer.
    pub max: usize,
    pub timeout: Duration,
}

/// What came back, without the key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub content_type: String,
    pub location: Option<String>,
    /// Seconds to wait, when the API asks for it.
    pub retry_after: Option<u64>,
    pub body: String,
    pub truncated: bool,
    /// The site refused the address the call came from: it was never read there.
    pub refused: Option<Refused>,
}

impl Answer {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Sends `call`, signed with `key`, by the way out when there is one.
pub async fn send(
    mut call: Call,
    auth: &Auth,
    mut key: Option<&mut Key>,
    out: Option<&way_out::Out>,
) -> Result<Answer, Failure> {
    if let Some(key) = key.as_deref_mut() {
        key.apply(auth, &mut call.url, &mut call.headers)?;
        if let Auth::Body { pointer } = auth {
            call.body = key.in_body(&call.body, pointer)?;
        }
    }
    let client = way_out::client_by(&call.url, call.policy, call.timeout, out).await?;
    let mut request = client.request(call.method, call.url).headers(call.headers);
    if !call.body.is_empty() {
        request = request.body(call.body);
    }
    let mut res = request
        .send()
        .await
        .map_err(|e| match out.and_then(|o| o.why()) {
            Some(why) => Failure::WayOut(why),
            None => send_failure(&e),
        })?;
    let headers = res.headers().clone();
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let hide = |text: String| match key.as_deref() {
        Some(key) => key.redact(&text),
        None => text,
    };
    let status = res.status().as_u16();
    let content_type = header("content-type").unwrap_or_default();
    let location = header("location").map(hide);
    let retry_after = header("retry-after").and_then(|v| v.trim().parse().ok());
    let mut bytes = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = res.chunk().await.map_err(|e| send_failure(&e))? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > call.max {
            bytes.truncate(call.max);
            truncated = true;
            break;
        }
    }
    let body = String::from_utf8_lossy(&bytes).into_owned();
    let refused = bragnan_ways_out::by_address(status, header, &body);
    Ok(Answer {
        status,
        content_type,
        location,
        retry_after,
        body: match key.as_deref() {
            Some(key) => key.redact(&body),
            None => body,
        },
        truncated,
        refused,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    const BASE: &str = "https://api.example.com/v1";

    #[test]
    fn a_call_never_leaves_the_address_of_its_connection() {
        let at = |path: &str| address(BASE, path, None, &Auth::Bearer);
        assert_eq!(
            at("/pages/1").unwrap().as_str(),
            "https://api.example.com/v1/pages/1"
        );
        assert_eq!(at("").unwrap().as_str(), "https://api.example.com/v1");
        for out in [
            "/../admin",
            "/%2e%2e/admin",
            "/pages/../../admin",
            "pages",
            "//evil.example/x",
            "@evil.example/x",
            "/a\\b",
            "/a#b",
        ] {
            assert!(at(out).is_err(), "{out}");
        }
        // Without a path of its own, the whole host is the connection.
        assert!(address("https://api.example.com", "/x", None, &Auth::None).is_ok());
        assert!(address("https://api.example.com", ".evil.example/x", None, &Auth::None).is_err());
    }

    #[test]
    fn query_values_are_written_one_by_one_and_never_the_key() {
        let auth = Auth::Query {
            name: "appid".into(),
            username: None,
        };
        let url = address(
            BASE,
            "/find?q=a",
            Some(&json!({ "n": 2, "tag": ["x", "y z"], "skip": null })),
            &auth,
        )
        .unwrap();
        assert_eq!(url.query(), Some("q=a&n=2&tag=x&tag=y+z"));
        assert!(address(BASE, "/find", Some(&json!({ "appid": "x" })), &auth).is_err());
        assert!(address(BASE, "/find?appid=x", None, &auth).is_err());
        assert!(address(BASE, "/find", Some(&json!({ "a": { "b": 1 } })), &auth).is_err());
    }

    #[test]
    fn a_key_goes_where_the_api_wants_it_and_is_hidden_after() {
        let mut url = Url::parse(BASE).unwrap();
        let mut headers = HeaderMap::new();
        let mut key = Key::new(Some("ada"), "s3cret/1+1");
        key.apply(&Auth::Basic { username: None }, &mut url, &mut headers)
            .unwrap();
        let sent = headers.get(AUTHORIZATION).unwrap();
        assert!(sent.is_sensitive());
        let encoded = STANDARD.encode("ada:s3cret/1+1");
        assert_eq!(sent.to_str().unwrap(), format!("Basic {encoded}"));
        assert_eq!(key.redact(&format!("you sent {encoded}")), "you sent [secret]");

        let mut key = Key::new(None, "s3cret/1+1");
        let name = "token".to_owned();
        let query = Auth::Query { name, username: None };
        key.apply(&query, &mut url, &mut headers).unwrap();
        assert!(url.as_str().ends_with("?token=s3cret%2F1%2B1"), "{url}");
        assert!(!key.redact(url.as_str()).contains("s3cret"), "{url}");

        // Two keys, both hidden.
        let mut url = Url::parse(BASE).unwrap();
        let mut two = Key::new(Some("app-key-1"), "s3cret");
        let name = "token".to_owned();
        let username = Some("key".to_owned());
        two.apply(&Auth::Query { name, username }, &mut url, &mut headers)
            .unwrap();
        assert_eq!(url.query(), Some("key=app-key-1&token=s3cret"));
        assert_eq!(two.redact(url.query().unwrap()), "key=[secret]&token=[secret]");

        let mut headers = HeaderMap::new();
        let auth = Auth::Header {
            name: "Authorization".into(),
            prefix: "DeepL-Auth-Key ".into(),
        };
        key.apply(&auth, &mut url, &mut headers).unwrap();
        assert_eq!(headers.get(AUTHORIZATION).unwrap(), "DeepL-Auth-Key s3cret/1+1");
        // A user name is needed for Basic.
        assert!(
            key.apply(&Auth::Basic { username: None }, &mut url, &mut headers)
                .is_err()
        );
    }

    #[test]
    fn a_key_goes_in_the_body_where_the_service_reads_it() {
        let key = Key::new(None, "s3cret-key");
        let put = |body: &str| key.in_body(body.as_bytes(), "/params/apikey");
        let read = |body: &str| serde_json::from_slice::<Value>(&put(body).unwrap()).unwrap();
        let sent = json!({ "method": "a", "params": { "apikey": "s3cret-key" } });
        assert_eq!(read(r#"{"method":"a"}"#), sent);
        assert_eq!(read(r#"{"method":"a","params":{}}"#), sent);
        assert_eq!(read(r#"{"params":{"id":1}}"#)["params"]["id"], 1);
        for bad in [
            "",
            "[]",
            "words",
            r#"[{"method":"a"}]"#,
            r#"{"params":[1]}"#,
            r#"{"params":{"apikey":"mine"}}"#,
        ] {
            assert!(put(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keys_are_never_set_by_hand() {
        for h in ["Authorization", "cookie", "Host"] {
            assert!(header_name(h).is_err());
        }
        assert!(header_name("Accept").is_ok());
        assert!(key_header("cookie").is_ok());
        assert!(key_header("Host").is_err());
    }
}
