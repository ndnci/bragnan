//! Company directories (ADR-0208): sign-in by SAML against a provider that signs its answers, sign-in with the
//! passwords of a directory that speaks LDAP, the roles that groups give, and accounts kept by SCIM.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{Router, body::Body};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bragnan_api::ratelimit::RateLimiter;
use bragnan_api::{AppState, router};
use bragnan_db::testing::{fresh_db, give_role};
use bragnan_db::{Db, sqlx};
use bragnan_identity::bootstrap::{self, BootstrapState};
use bragnan_settings::Environment;
use http::{HeaderMap, Request, StatusCode, header};
use http_body_util::BodyExt;
use lber::common::TagClass;
use lber::structure::{PL, StructureTag};
use samael::{
    AuthnResponseParams, CertificateParams, IdentityProvider, KeySpec, PrivateKey, ResponseAttribute,
    ResponseSigning, UnverifiedAuthnRequest,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;
use uuid::Uuid;

const PASSWORD: &str = "correct horse battery staple";
const HERE: &str = "http://localhost:3000";

// ── The instance ─────────────────────────────────────────────────────────────

struct Instance {
    app: Router,
    db: Db,
}

/// Somebody signed in: with cookies in a browser, or with a key.
#[derive(Clone)]
enum As {
    Nobody,
    Browser { cookies: String, csrf: String },
    Key(String),
}

async fn instance(settings: &[(&str, &str)]) -> Instance {
    let settings: HashMap<String, String> = settings
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
    let db = fresh_db().await;
    let storage = std::env::temp_dir().join(format!("bragnan-company-{}", Uuid::now_v7()));
    let environment = Environment::new(move |k| match k {
        "BRAGNAN_MODE" => Some("test".into()),
        "BRAGNAN_PUBLIC_URL" => Some(HERE.into()),
        "DATABASE_URL" => Some("postgres://unused".into()),
        "BRAGNAN_STORAGE_DIR" => Some(storage.to_string_lossy().into_owned()),
        other => settings.get(other).cloned(),
    });
    let envelope = bragnan_vault::Envelope::new(Arc::new(bragnan_vault::Keyring::from_key(1, [8u8; 32])));
    let cfg = environment.load(db.system(), &envelope).await.expect("config");
    let mut state = AppState {
        environment,
        ..AppState::new(cfg, db.clone(), envelope)
    };
    // One story signs in more often than a person does.
    state.auth_limiter = Arc::new(RateLimiter::new(1_000, std::time::Duration::from_secs(300)));
    Instance {
        app: router(state),
        db,
    }
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(header::SET_COOKIE).iter().find_map(|v| {
        let pair = v.to_str().ok()?.split(';').next()?;
        pair.strip_prefix(&format!("{name}="))
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    })
}

fn browser(headers: &HeaderMap) -> As {
    let csrf = cookie(headers, "bragnan_csrf").unwrap();
    As::Browser {
        cookies: format!(
            "bragnan_session={}; bragnan_csrf={csrf}",
            cookie(headers, "bragnan_session").unwrap()
        ),
        csrf,
    }
}

fn code(v: &Value) -> (&str, &str) {
    let f = &v["fields"][0];
    (
        f["field"].as_str().unwrap_or_default(),
        f["code"].as_str().unwrap_or_default(),
    )
}

impl Instance {
    async fn raw(&self, req: Request<Body>) -> (StatusCode, HeaderMap, Value) {
        let res = self.app.clone().oneshot(req).await.expect("response");
        let (status, headers) = (res.status(), res.headers().clone());
        let bytes = res.into_body().collect().await.expect("body").to_bytes();
        let v = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        (status, headers, v)
    }

    async fn send(&self, who: &As, method: &str, path: &str, body: Value) -> (StatusCode, HeaderMap, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header(header::CONTENT_TYPE, "application/json");
        req = match who {
            As::Nobody => req,
            As::Browser { cookies, csrf } => req.header(header::COOKIE, cookies).header("x-csrf-token", csrf),
            As::Key(k) => req.header(header::AUTHORIZATION, format!("Bearer {k}")),
        };
        let body = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        self.raw(req.body(body).unwrap()).await
    }

    /// Ada, who set the instance up.
    async fn ada(&self) -> As {
        let BootstrapState::Issued { token, .. } =
            bootstrap::ensure_token(&self.db, time::Duration::minutes(5))
                .await
                .unwrap()
        else {
            panic!("token expected");
        };
        let (s, h, v) = self
            .send(
                &As::Nobody,
                "POST",
                "/setup/bootstrap",
                json!({
                    "token": token.expose(), "email": "ada@example.test", "password": PASSWORD,
                    "display_name": "Ada", "locale": "en", "timezone": "UTC"
                }),
            )
            .await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        browser(&h)
    }

    async fn login(&self, name: &str, password: &str) -> (StatusCode, HeaderMap, Value) {
        self.send(
            &As::Nobody,
            "POST",
            "/auth/login",
            json!({ "email": name, "password": password, "client": "web" }),
        )
        .await
    }

    /// The role of an account by its address: `member`, `guest`…
    async fn role_of(&self, email: &str) -> String {
        sqlx::query_scalar(
            "SELECT coalesce(r.key, r.name) FROM users u JOIN roles r ON r.id = u.role_id WHERE u.email = $1",
        )
        .bind(email)
        .fetch_one(self.db.system())
        .await
        .unwrap()
    }

    async fn provided(&self, role: &str) -> Uuid {
        sqlx::query_scalar("SELECT provided_role(t.id, $1) FROM tenants t")
            .bind(role)
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }

    async fn id_of(&self, email: &str) -> Uuid {
        sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
            .bind(email)
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }

    async fn groups(&self, who: &As, list: &[(&str, &str)]) -> (StatusCode, Value) {
        let mut groups = vec![];
        for (name, role) in list {
            groups.push(json!({ "name": name, "role_id": self.provided(role).await }));
        }
        let (s, _, v) = self
            .send(who, "PUT", "/admin/directory/groups", json!({ "groups": groups }))
            .await;
        (s, v)
    }

    async fn key(&self, who: &As) -> As {
        let (s, _, v) = self.send(who, "POST", "/admin/directory/key", json!({})).await;
        assert_eq!(s, StatusCode::CREATED, "{v}");
        As::Key(v["key"].as_str().unwrap().to_owned())
    }

    async fn count(&self, what: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
            .bind(what)
            .fetch_one(self.db.system())
            .await
            .unwrap()
    }
}

// ── A directory that speaks LDAP ─────────────────────────────────────────────

struct Entry {
    dn: &'static str,
    password: Mutex<&'static str>,
    attributes: Mutex<Vec<(&'static str, Vec<&'static str>)>>,
}

#[derive(Default)]
struct Ldap {
    entries: Vec<Entry>,
    /// Names given with an empty password.
    empty: Mutex<Vec<String>>,
}

fn bytes(t: &StructureTag) -> Vec<u8> {
    match &t.payload {
        PL::P(b) => b.clone(),
        PL::C(_) => vec![],
    }
}

fn text(t: &StructureTag) -> String {
    String::from_utf8(bytes(t)).unwrap()
}

fn parts(t: &StructureTag) -> &[StructureTag] {
    match &t.payload {
        PL::P(_) => &[],
        PL::C(all) => all,
    }
}

fn tag(class: TagClass, id: u64, payload: PL) -> StructureTag {
    StructureTag { class, id, payload }
}

fn octets(s: &str) -> StructureTag {
    tag(TagClass::Universal, 4, PL::P(s.as_bytes().to_vec()))
}

/// LDAPResult: a code, and two empty texts.
fn result(op: u64, rc: u8) -> StructureTag {
    tag(
        TagClass::Application,
        op,
        PL::C(vec![
            tag(TagClass::Universal, 10, PL::P(vec![rc])),
            octets(""),
            octets(""),
        ]),
    )
}

impl Entry {
    fn new(dn: &'static str, password: &'static str, attributes: &[(&'static str, &[&'static str])]) -> Self {
        Self {
            dn,
            password: Mutex::new(password),
            attributes: Mutex::new(attributes.iter().map(|(k, v)| (*k, v.to_vec())).collect()),
        }
    }

    fn fits(&self, filter: &StructureTag) -> bool {
        let all = parts(filter);
        match filter.id {
            0 => all.iter().all(|f| self.fits(f)),
            1 => all.iter().any(|f| self.fits(f)),
            2 => !self.fits(&all[0]),
            3 => {
                let (name, value) = (text(&all[0]), text(&all[1]));
                self.attributes.lock().unwrap().iter().any(|(k, v)| {
                    k.eq_ignore_ascii_case(&name) && v.iter().any(|x| x.eq_ignore_ascii_case(&value))
                })
            }
            7 => true,
            other => panic!("a filter this directory does not know: {other}"),
        }
    }
}

impl Ldap {
    fn answer(&self, op: &StructureTag) -> Vec<StructureTag> {
        let all = parts(op);
        match op.id {
            0 => {
                let (dn, password) = (text(&all[1]), text(&all[2]));
                if password.is_empty() {
                    // As real ones do: a visit without a name.
                    self.empty.lock().unwrap().push(dn);
                    return vec![result(1, 0)];
                }
                let right = self
                    .entries
                    .iter()
                    .any(|e| e.dn.eq_ignore_ascii_case(&dn) && *e.password.lock().unwrap() == password);
                vec![result(1, if right { 0 } else { 49 })]
            }
            3 => {
                let mut out: Vec<StructureTag> = self
                    .entries
                    .iter()
                    .filter(|e| e.fits(&all[6]))
                    .map(|e| {
                        let attributes = e
                            .attributes
                            .lock()
                            .unwrap()
                            .iter()
                            .map(|(k, v)| {
                                let values = v.iter().map(|x| octets(x)).collect();
                                tag(
                                    TagClass::Universal,
                                    16,
                                    PL::C(vec![octets(k), tag(TagClass::Universal, 17, PL::C(values))]),
                                )
                            })
                            .collect();
                        tag(
                            TagClass::Application,
                            4,
                            PL::C(vec![
                                octets(e.dn),
                                tag(TagClass::Universal, 16, PL::C(attributes)),
                            ]),
                        )
                    })
                    .collect();
                out.push(result(5, 0));
                out
            }
            _ => vec![],
        }
    }
}

async fn serve(ldap: Arc<Ldap>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("ldap://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let ldap = ldap.clone();
            tokio::spawn(async move {
                let mut read = Vec::new();
                let mut some = [0u8; 4096];
                loop {
                    while let Ok((rest, message)) = lber::parse::parse_tag(&read) {
                        let used = read.len() - rest.len();
                        let all = parts(&message);
                        let mut out = bytes::BytesMut::new();
                        for a in ldap.answer(&all[1]) {
                            let whole = tag(TagClass::Universal, 16, PL::C(vec![all[0].clone(), a]));
                            lber::write::encode_into(&mut out, whole).unwrap();
                        }
                        if socket.write_all(&out).await.is_err() {
                            return;
                        }
                        read.drain(..used);
                    }
                    match socket.read(&mut some).await {
                        Ok(n) if n > 0 => read.extend_from_slice(&some[..n]),
                        _ => return,
                    }
                }
            });
        }
    });
    address
}

const BASE: &str = "dc=example,dc=test";

fn company() -> Arc<Ldap> {
    Arc::new(Ldap {
        entries: vec![
            Entry::new("cn=reader,dc=example,dc=test", "read only", &[]),
            Entry::new(
                "uid=grace,ou=people,dc=example,dc=test",
                "grace there",
                &[
                    ("entryUUID", &["5f1c"]),
                    ("uid", &["grace"]),
                    ("mail", &["Grace@Example.test"]),
                    ("givenName", &["Grace"]),
                    ("sn", &["Hopper"]),
                    ("memberOf", &["cn=Readers,ou=groups,dc=example,dc=test"]),
                ],
            ),
            Entry::new(
                "uid=ada,ou=people,dc=example,dc=test",
                "ada there",
                &[
                    ("entryUUID", &["77aa"]),
                    ("uid", &["ada"]),
                    ("mail", &["ada@example.test"]),
                    ("memberOf", &["cn=Readers,ou=groups,dc=example,dc=test"]),
                ],
            ),
            // Two entries that answer to one name.
            Entry::new(
                "uid=twin,ou=a,dc=example,dc=test",
                "twin there",
                &[("uid", &["twin"])],
            ),
            Entry::new(
                "uid=twin,ou=b,dc=example,dc=test",
                "twin there",
                &[("uid", &["twin"])],
            ),
        ],
        ..Default::default()
    })
}

async fn with_ldap(ldap: &Arc<Ldap>, extra: &[(&str, &str)]) -> Instance {
    let address = serve(ldap.clone()).await;
    let mut all = vec![
        ("BRAGNAN_LDAP_URL", address.as_str()),
        ("BRAGNAN_LDAP_ENCRYPTION", "none"),
        ("BRAGNAN_LDAP_BASE_DN", BASE),
        ("BRAGNAN_LDAP_BIND_DN", "cn=reader,dc=example,dc=test"),
        ("BRAGNAN_LDAP_BIND_PASSWORD", "read only"),
        ("BRAGNAN_LDAP_NAME", "Example"),
    ];
    all.extend_from_slice(extra);
    instance(&all).await
}

#[tokio::test]
async fn the_passwords_of_a_directory_open_an_account_and_its_groups_give_a_role() {
    let ldap = company();
    let i = with_ldap(&ldap, &[("BRAGNAN_LDAP_CREATE_ACCOUNTS", "true")]).await;
    let ada = i.ada().await;
    let (_, _, status) = i.send(&As::Nobody, "GET", "/auth/oidc", Value::Null).await;
    assert_eq!(
        (&status["directory"], &status["enabled"]),
        (&json!("Example"), &json!(false))
    );
    let (s, v) = i
        .groups(&ada, &[("Readers", "guest"), ("Writers", "member")])
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // The wrong password, nobody, two people at once: the same answer, and no account.
    for (name, password) in [
        ("grace", "wrong"),
        ("nobody", "grace there"),
        ("twin", "twin there"),
        ("*", "grace there"),
        ("grace)(uid=*", "grace there"),
    ] {
        let (s, _, v) = i.login(name, password).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{name}: {v}");
    }
    // An empty password never reaches the directory, which would say yes to it.
    let (s, _, _) = i.login("grace", "").await;
    assert!(s.is_client_error(), "{s}");
    assert_eq!(*ldap.empty.lock().unwrap(), Vec::<String>::new());

    let (s, h, v) = i.login(" Grace ", "grace there").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let grace = browser(&h);
    let (_, _, me) = i.send(&grace, "GET", "/me", Value::Null).await;
    assert_eq!(me["user"]["email"], "grace@example.test");
    assert_eq!(me["user"]["display_name"], "Grace Hopper");
    assert_eq!(i.role_of("grace@example.test").await, "guest");

    // Another group there is another role here at the following sign-in; none takes the role back.
    let in_groups = |groups: &[&'static str]| {
        let entry = &ldap.entries[1];
        let mut all = entry.attributes.lock().unwrap();
        all.iter_mut().find(|(k, _)| *k == "memberOf").unwrap().1 = groups.to_vec();
    };
    in_groups(&["cn=Writers,ou=groups,dc=example,dc=test"]);
    assert_eq!(
        i.login("grace@example.test", "grace there").await.0,
        StatusCode::OK
    );
    assert_eq!(i.role_of("grace@example.test").await, "member");
    in_groups(&[
        "cn=Writers,ou=groups,dc=example,dc=test",
        "cn=Readers,ou=groups,dc=example,dc=test",
    ]);
    i.login("grace", "grace there").await;
    // The first of the list counts, whatever the order there.
    assert_eq!(i.role_of("grace@example.test").await, "guest");
    in_groups(&["cn=Others,ou=groups,dc=example,dc=test"]);
    i.login("grace", "grace there").await;
    assert_eq!(i.role_of("grace@example.test").await, "member");

    // What an administrator gives by hand stays while no group has a say.
    let guest = i.provided("guest").await;
    let id = i.id_of("grace@example.test").await;
    let (s, _, v) = i
        .send(
            &ada,
            "PUT",
            &format!("/admin/users/{id}/role"),
            json!({ "role_id": guest }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    i.login("grace", "grace there").await;
    assert_eq!(i.role_of("grace@example.test").await, "guest");

    // Ada has an account with the address of an entry: it is not hers to anyone who is that entry.
    let (s, _, v) = i.login("ada", "ada there").await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("email", "no_account"))
    );
    // Her own password still opens it.
    assert_eq!(i.login("ada@example.test", PASSWORD).await.0, StatusCode::OK);
}

#[tokio::test]
async fn an_account_is_linked_to_the_directory_with_both_passwords() {
    let ldap = company();
    let i = with_ldap(&ldap, &[]).await;
    let ada = i.ada().await;
    // Nobody new, unless an administrator says so.
    let (s, _, v) = i.login("grace", "grace there").await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("email", "no_account"))
    );

    let link = async |password: &str, theirs: &str| {
        let body = json!({ "password": password, "login": "ada", "directory_password": theirs });
        i.send(&ada, "POST", "/me/identities/directory", body).await
    };
    let (_, _, v) = link("not mine", "ada there").await;
    assert_eq!(code(&v), ("password", "incorrect"));
    let (_, _, v) = link(PASSWORD, "not theirs").await;
    assert_eq!(code(&v), ("directory_password", "incorrect"));
    let (s, _, v) = link(PASSWORD, "ada there").await;
    assert_eq!(s, StatusCode::NO_CONTENT, "{v}");
    let (_, _, all) = i.send(&ada, "GET", "/me/identities", Value::Null).await;
    assert_eq!(all[0]["way"], "ldap");

    i.groups(&ada, &[("Readers", "guest")]).await;
    let (s, _, v) = i.login("ada", "ada there").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    // Who runs the instance is not decided elsewhere.
    assert_eq!(i.role_of("ada@example.test").await, "owner");

    let id = all[0]["id"].as_str().unwrap();
    let (s, _, _) = i
        .send(&ada, "DELETE", &format!("/me/identities/{id}"), Value::Null)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, _, v) = i.login("ada", "ada there").await;
    assert_eq!(code(&v), ("email", "no_account"));
}

#[tokio::test]
async fn a_directory_that_is_down_keeps_nobody_with_a_password_out() {
    let i = instance(&[
        // Nothing listens there.
        ("BRAGNAN_LDAP_URL", "ldap://127.0.0.1:1"),
        ("BRAGNAN_LDAP_ENCRYPTION", "none"),
        ("BRAGNAN_LDAP_BASE_DN", BASE),
    ])
    .await;
    i.ada().await;
    assert_eq!(i.login("ada@example.test", PASSWORD).await.0, StatusCode::OK);
    assert_eq!(
        i.login("ada@example.test", "wrong").await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

// ── A SAML provider ──────────────────────────────────────────────────────────

const PROVIDER: &str = "https://id.example.test/metadata";

fn provider(name: &str) -> IdentityProvider {
    let key = PrivateKey::generate(KeySpec::EcP256).unwrap();
    IdentityProvider::with_self_signed(key, &CertificateParams::new(name, 30)).unwrap()
}

fn metadata(idp: &IdentityProvider) -> String {
    format!(
        r#"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="{PROVIDER}">
  <md:IDPSSODescriptor protocolSupportEnumeration="urn:oasis:names:tc:SAML:2.0:protocol">
    <md:KeyDescriptor use="signing"><ds:KeyInfo xmlns:ds="http://www.w3.org/2000/09/xmldsig#"><ds:X509Data>
      <ds:X509Certificate>{}</ds:X509Certificate></ds:X509Data></ds:KeyInfo></md:KeyDescriptor>
    <md:SingleSignOnService Binding="urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect" Location="https://id.example.test/sso"/>
  </md:IDPSSODescriptor>
</md:EntityDescriptor>"#,
        idp.certificate().to_base64()
    )
}

struct Asked {
    /// The identifier of the request, and what travels with it.
    request: String,
    state: String,
    binding: String,
}

impl Instance {
    fn read_request(&self, url: &str, binding: String) -> Asked {
        assert!(url.starts_with("https://id.example.test/sso?"), "{url}");
        let state = url::Url::parse(url)
            .unwrap()
            .query_pairs()
            .find(|(k, _)| k == "RelayState")
            .unwrap()
            .1
            .into_owned();
        let request = UnverifiedAuthnRequest::from_redirect_url(url).unwrap();
        Asked {
            request: request.unverified_request().id.clone(),
            state,
            binding,
        }
    }

    async fn saml_start(&self) -> Asked {
        let (s, h, v) = self
            .send(&As::Nobody, "GET", "/auth/saml/start", Value::Null)
            .await;
        assert_eq!(s, StatusCode::SEE_OTHER, "{v}");
        let set = h[header::SET_COOKIE].to_str().unwrap();
        assert!(
            set.contains("HttpOnly")
                && set.contains("SameSite=Lax")
                && set.contains("Path=/api/v1/auth/saml")
        );
        let binding = cookie(&h, "bragnan_saml").unwrap();
        self.read_request(h[header::LOCATION].to_str().unwrap(), binding)
    }

    /// What the page of the provider sends, without any cookie; then where the browser is sent.
    async fn saml_answer(&self, state: &str, xml: &str) -> String {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("SAMLResponse", &STANDARD.encode(xml))
            .append_pair("RelayState", state)
            .finish();
        let (s, h, v) = self
            .raw(
                Request::post("/api/v1/auth/saml/acs")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(form))
                    .unwrap(),
            )
            .await;
        assert_eq!(s, StatusCode::SEE_OTHER, "{v}");
        assert_eq!(cookie(&h, "bragnan_session"), None, "nobody is signed in yet");
        h[header::LOCATION].to_str().unwrap().to_owned()
    }

    async fn saml_finish(&self, to: &str, cookies: &str) -> (String, HeaderMap) {
        let path = to.strip_prefix(HERE).unwrap();
        let (s, h, v) = self
            .raw(
                Request::get(path)
                    .header(header::COOKIE, cookies)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(s, StatusCode::SEE_OTHER, "{v}");
        (h[header::LOCATION].to_str().unwrap().to_owned(), h)
    }

    /// A whole sign-in, with these attributes.
    async fn saml(&self, idp: &IdentityProvider, name_id: &str, groups: &[&str]) -> (String, HeaderMap) {
        let asked = self.saml_start().await;
        let xml = answer(idp, &asked.request, name_id, groups);
        let to = self.saml_answer(&asked.state, &xml).await;
        self.saml_finish(&to, &format!("bragnan_saml={}", asked.binding))
            .await
    }
}

fn answer(idp: &IdentityProvider, request: &str, name_id: &str, groups: &[&str]) -> String {
    let address = format!("{name_id}@example.test");
    let attributes = [
        ResponseAttribute::new("email", &address),
        ResponseAttribute::new("firstName", "Grace"),
        ResponseAttribute::new("lastName", "Hopper"),
        ResponseAttribute::many("groups", groups),
    ];
    let attributes = &attributes[..if groups.is_empty() { 3 } else { 4 }];
    let (audience, acs) = (
        format!("{HERE}/api/v1/auth/saml/metadata"),
        format!("{HERE}/api/v1/auth/saml/acs"),
    );
    idp.sign_authn_response(
        &AuthnResponseParams::new(PROVIDER, &audience, &acs, name_id)
            .in_response_to(request)
            .attributes(attributes)
            .signing(ResponseSigning::Assertion),
    )
    .unwrap()
}

const NO: &str = "http://localhost:3000/login#oidc=failed";

#[tokio::test]
async fn a_saml_provider_signs_people_in_once_in_the_browser_that_asked() {
    let idp = provider("id.example.test");
    let xml = metadata(&idp);
    let i = instance(&[
        ("BRAGNAN_SAML_METADATA", &xml),
        ("BRAGNAN_SAML_NAME", "Example ID"),
        ("BRAGNAN_SAML_CREATE_ACCOUNTS", "true"),
    ])
    .await;
    let ada = i.ada().await;
    let (_, _, status) = i.send(&As::Nobody, "GET", "/auth/oidc", Value::Null).await;
    assert_eq!(status["saml"], "Example ID");
    let (s, h, own) = i
        .send(&As::Nobody, "GET", "/auth/saml/metadata", Value::Null)
        .await;
    assert_eq!(
        (s, &h[header::CONTENT_TYPE]),
        (StatusCode::OK, &"application/samlmetadata+xml".parse().unwrap())
    );
    let own = own.as_str().unwrap();
    assert!(
        own.contains("/api/v1/auth/saml/acs") && own.contains("entityID"),
        "{own}"
    );

    i.groups(&ada, &[("readers", "guest")]).await;
    let (to, h) = i.saml(&idp, "grace", &["Readers", "Others"]).await;
    assert_eq!(to, "http://localhost:3000/");
    let (_, _, me) = i.send(&browser(&h), "GET", "/me", Value::Null).await;
    assert_eq!(me["user"]["display_name"], "Grace Hopper");
    assert_eq!(i.role_of("grace@example.test").await, "guest");
    // Out of every group there: the provider then says nothing of groups.
    i.saml(&idp, "grace", &[]).await;
    assert_eq!(i.role_of("grace@example.test").await, "member");

    // Another browser that was handed the end of the way opens nothing, and spends it.
    let asked = i.saml_start().await;
    let right = answer(&idp, &asked.request, "grace", &[]);
    let to = i.saml_answer(&asked.state, &right).await;
    assert!(to.contains("/finish?ticket="), "{to}");
    assert_eq!(i.saml_finish(&to, "").await.0, NO);
    let mine = format!("bragnan_saml={}", asked.binding);
    assert_eq!(i.saml_finish(&to, &mine).await.0, NO);
    // The same answer again, for the same request or for another one.
    let to = i.saml_answer(&asked.state, &right).await;
    assert_eq!(i.saml_finish(&to, &mine).await.0, NO);
    let another = i.saml_start().await;
    let to = i.saml_answer(&another.state, &right).await;
    assert_eq!(
        i.saml_finish(&to, &format!("bragnan_saml={}", another.binding))
            .await
            .0,
        NO
    );
    // One nobody asked for.
    let to = i.saml_answer("", &right).await;
    assert_eq!(i.saml_finish(&to, "").await.0, NO);

    // Signed by somebody else, not signed, or changed on the way.
    let tampered = |xml: &str| xml.replace("grace", "ada00");
    for forge in 0..3 {
        let asked = i.saml_start().await;
        let xml = match forge {
            0 => answer(&provider("id.example.test"), &asked.request, "grace", &[]),
            1 => {
                let xml = answer(&idp, &asked.request, "grace", &[]);
                let (from, rest) = (
                    xml.find("<ds:Signature").unwrap(),
                    xml.find("</ds:Signature>").unwrap(),
                );
                format!("{}{}", &xml[..from], &xml[rest + "</ds:Signature>".len()..])
            }
            _ => tampered(&answer(&idp, &asked.request, "grace", &[])),
        };
        let to = i.saml_answer(&asked.state, &xml).await;
        let (to, h) = i
            .saml_finish(&to, &format!("bragnan_saml={}", asked.binding))
            .await;
        assert_eq!(
            (to.as_str(), cookie(&h, "bragnan_session")),
            (NO, None),
            "{forge}"
        );
    }

    // Somebody whose address is the one of an account does not get that account.
    assert_eq!(
        i.saml(&idp, "ada", &[]).await.0,
        "http://localhost:3000/login#oidc=no_account"
    );
}

#[tokio::test]
async fn an_account_is_linked_to_a_saml_provider() {
    let idp = provider("id.example.test");
    let xml = metadata(&idp);
    let i = instance(&[("BRAGNAN_SAML_METADATA", &xml)]).await;
    let ada = i.ada().await;
    let (_, _, v) = i
        .send(
            &ada,
            "POST",
            "/me/identities/saml",
            json!({ "password": "wrong" }),
        )
        .await;
    assert_eq!(code(&v), ("password", "incorrect"));
    let (s, h, v) = i
        .send(
            &ada,
            "POST",
            "/me/identities/saml",
            json!({ "password": PASSWORD }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let asked = i.read_request(v["url"].as_str().unwrap(), cookie(&h, "bragnan_saml").unwrap());
    let to = i
        .saml_answer(&asked.state, &answer(&idp, &asked.request, "lovelace", &[]))
        .await;
    let As::Browser { cookies, .. } = &ada else {
        unreachable!()
    };
    let (to, _) = i
        .saml_finish(&to, &format!("{cookies}; bragnan_saml={}", asked.binding))
        .await;
    assert_eq!(to, "http://localhost:3000/account/security#oidc=linked");
    let (to, h) = i.saml(&idp, "lovelace", &[]).await;
    assert_eq!(to, "http://localhost:3000/");
    let (_, _, me) = i.send(&browser(&h), "GET", "/me", Value::Null).await;
    assert_eq!(me["user"]["email"], "ada@example.test");
}

// ── SCIM ─────────────────────────────────────────────────────────────────────

const ON: (&str, &str) = ("BRAGNAN_FEATURE_SCIM", "on");

fn grace() -> Value {
    json!({
        "schemas": ["urn:ietf:params:scim:schemas:core:2.0:User"],
        "userName": "grace@corp", "externalId": "e-1", "active": true,
        "name": { "givenName": "Grace", "familyName": "Hopper" },
        "emails": [{ "value": "grace@example.test", "type": "work", "primary": true }],
    })
}

fn patch(operations: Value) -> Value {
    json!({ "schemas": ["urn:ietf:params:scim:api:messages:2.0:PatchOp"], "Operations": operations })
}

#[tokio::test]
async fn the_key_of_a_directory_opens_its_addresses_and_nothing_else() {
    let off = instance(&[]).await;
    let ada = off.ada().await;
    let (_, _, v) = off.send(&ada, "GET", "/admin/directory", Value::Null).await;
    assert_eq!((&v["on"], &v["key"]), (&json!(false), &Value::Null));
    let key = off.key(&ada).await;
    let (s, _, _) = off.send(&key, "GET", "/scim/v2/Users", Value::Null).await;
    assert_eq!(s, StatusCode::NOT_FOUND, "off until an administrator turns it on");

    let i = instance(&[ON]).await;
    let ada = i.ada().await;
    let key = i.key(&ada).await;
    for who in [
        &As::Nobody,
        &ada,
        &As::Key("bgd_nothing".into()),
        &As::Key("bgk_x".into()),
    ] {
        let (s, _, v) = i.send(who, "GET", "/scim/v2/Users", Value::Null).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        assert_eq!(v["schemas"][0], "urn:ietf:params:scim:api:messages:2.0:Error");
        assert_eq!(v["status"], "401");
    }
    let (s, h, v) = i.send(&key, "GET", "/scim/v2/Users", Value::Null).await;
    assert_eq!((s, &v["totalResults"]), (StatusCode::OK, &json!(1)), "{v}");
    assert_eq!(h[header::CONTENT_TYPE], "application/scim+json");
    for path in ["/me", "/admin/users", "/admin/directory", "/runs"] {
        let (s, _, _) = i.send(&key, "GET", path, Value::Null).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{path}");
    }
    let (_, _, v) = i.send(&ada, "GET", "/admin/directory", Value::Null).await;
    assert_eq!(v["address"], "http://localhost:3000/api/v1/scim/v2");
    assert_eq!(v["key"]["stopped"], false);
    assert!(v["key"]["last_used_at"].is_string(), "{v}");

    // Another key takes its place; taken away, there is none.
    let second = i.key(&ada).await;
    assert_eq!(
        i.send(&key, "GET", "/scim/v2/Users", Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        i.send(&second, "GET", "/scim/v2/Users", Value::Null).await.0,
        StatusCode::OK
    );
    let (s, _, _) = i.send(&ada, "DELETE", "/admin/directory/key", Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        i.send(&second, "GET", "/scim/v2/Users", Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_directory_makes_accounts_changes_them_and_closes_them() {
    let i = instance(&[ON]).await;
    let ada = i.ada().await;
    let key = i.key(&ada).await;
    let (s, _, v) = i.send(&key, "POST", "/scim/v2/Users", grace()).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(
        (&v["userName"], &v["externalId"], &v["active"], &v["displayName"]),
        (
            &json!("grace@corp"),
            &json!("e-1"),
            &json!(true),
            &json!("Grace Hopper")
        )
    );
    let id = v["id"].as_str().unwrap().to_owned();
    let user = format!("/scim/v2/Users/{id}");
    assert_eq!(v["meta"]["location"], format!("{HERE}/api/v1{user}"));
    assert_eq!(i.count("admin.user.provisioned").await, 1);
    let (s, _, v) = i.send(&key, "POST", "/scim/v2/Users", grace()).await;
    assert_eq!((s, &v["scimType"]), (StatusCode::CONFLICT, &json!("uniqueness")));

    let find = async |filter: &str| {
        let q: String = url::form_urlencoded::byte_serialize(filter.as_bytes()).collect();
        let (s, _, v) = i
            .send(&key, "GET", &format!("/scim/v2/Users?filter={q}"), Value::Null)
            .await;
        (s, v["totalResults"].as_i64())
    };
    assert_eq!(
        find("userName eq \"GRACE@corp\"").await,
        (StatusCode::OK, Some(1))
    );
    assert_eq!(find("externalId eq \"e-1\"").await, (StatusCode::OK, Some(1)));
    assert_eq!(find("userName eq \"nobody\"").await, (StatusCode::OK, Some(0)));
    assert_eq!(find("userName sw \"g\"").await.0, StatusCode::BAD_REQUEST);

    // Entra writes its changes this way: without a path, and booleans as text.
    let (s, _, v) = i
        .send(
            &key,
            "PATCH",
            &user,
            patch(json!([
                { "op": "Replace", "value": { "name.familyName": "Murray Hopper" } },
                { "op": "Replace", "path": "emails[type eq \"work\"].value", "value": "other@example.test" },
            ])),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["name"]["familyName"], "Murray Hopper");
    assert_eq!(v["name"]["givenName"], "Grace");
    // The address decides who signs in: it is not the directory's to change.
    assert_eq!(v["emails"][0]["value"], "grace@example.test");

    let off = patch(json!([{ "op": "Replace", "path": "active", "value": "False" }]));
    let (s, _, v) = i.send(&key, "PATCH", &user, off).await;
    assert_eq!((s, &v["active"]), (StatusCode::OK, &json!(false)), "{v}");
    // The audit log says that the directory did it, not only whose key it was.
    let via: Option<String> =
        sqlx::query_scalar("SELECT metadata->>'via' FROM audit_log WHERE action = 'admin.user.deactivated'")
            .fetch_one(i.db.system())
            .await
            .unwrap();
    assert_eq!(via.as_deref(), Some("scim"));
    let on = patch(json!([{ "op": "replace", "value": { "active": true } }]));
    let (_, _, v) = i.send(&key, "PATCH", &user, on).await;
    assert_eq!(v["active"], true);

    // Deleted there is closed here, and out of the directory's sight; the same person again finds everything.
    let (s, _, _) = i.send(&key, "DELETE", &user, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(
        i.send(&key, "GET", &user, Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let closed: bool = sqlx::query_scalar("SELECT disabled_at IS NOT NULL FROM users WHERE id = $1::uuid")
        .bind(&id)
        .fetch_one(i.db.system())
        .await
        .unwrap();
    assert!(closed);
    let (s, _, v) = i.send(&key, "POST", "/scim/v2/Users", grace()).await;
    assert_eq!(
        (s, v["id"].as_str()),
        (StatusCode::CREATED, Some(id.as_str())),
        "{v}"
    );
    assert_eq!(v["active"], true);

    // Ada made the key, and runs the instance: it cannot close her account.
    let hers = format!("/scim/v2/Users/{}", i.id_of("ada@example.test").await);
    let (s, _, _) = i.send(&key, "DELETE", &hers, Value::Null).await;
    assert!(s.is_client_error(), "{s}");
    assert_eq!(i.login("ada@example.test", PASSWORD).await.0, StatusCode::OK);
}

#[tokio::test]
async fn an_account_made_by_the_directory_is_found_at_the_first_sign_in() {
    let ldap = company();
    let i = with_ldap(&ldap, &[ON]).await;
    let ada = i.ada().await;
    let key = i.key(&ada).await;
    let (_, _, made) = i.send(&key, "POST", "/scim/v2/Users", grace()).await;
    // Neither recognizing by address nor new accounts are on: this one is the directory's own.
    let (s, h, v) = i.login("grace", "grace there").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (_, _, me) = i.send(&browser(&h), "GET", "/me", Value::Null).await;
    assert_eq!(me["user"]["id"], made["id"]);
    // Closed by the directory, its password opens nothing any more, nor does what was open.
    let user = format!("/scim/v2/Users/{}", made["id"].as_str().unwrap());
    i.send(&key, "DELETE", &user, Value::Null).await;
    assert_eq!(
        i.send(&browser(&h), "GET", "/me", Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(i.login("grace", "grace there").await.0, StatusCode::UNAUTHORIZED);
    // An account that Ada made herself is never taken by its address.
    let (s, _, v) = i.login("ada", "ada there").await;
    assert_eq!(
        (s, code(&v)),
        (StatusCode::UNPROCESSABLE_ENTITY, ("email", "no_account"))
    );
}

#[tokio::test]
async fn the_groups_of_the_directory_give_roles_at_once() {
    let i = instance(&[ON]).await;
    let ada = i.ada().await;
    let key = i.key(&ada).await;
    let (_, _, v) = i.send(&key, "POST", "/scim/v2/Users", grace()).await;
    let id = v["id"].as_str().unwrap().to_owned();
    let role = async || i.role_of("grace@example.test").await;
    i.groups(&ada, &[("Readers", "guest"), ("Chiefs", "administrator")])
        .await;
    assert_eq!(role().await, "member");

    let member = json!([{ "value": id }]);
    let (s, _, v) = i
        .send(
            &key,
            "POST",
            "/scim/v2/Groups",
            json!({ "displayName": "readers", "externalId": "g-1", "members": member }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["members"][0]["display"], "Grace Hopper");
    let group = format!("/scim/v2/Groups/{}", v["id"].as_str().unwrap());
    assert_eq!(role().await, "guest");
    let (_, _, d) = i.send(&ada, "GET", "/admin/directory", Value::Null).await;
    assert_eq!(d["known_groups"], json!(["readers"]));

    // The list changes: so does the role, without waiting for a sign-in.
    let (s, v) = i.groups(&ada, &[("Chiefs", "administrator")]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(role().await, "member");
    i.groups(&ada, &[("Readers", "guest")]).await;
    assert_eq!(role().await, "guest");

    // Out of the group, the way Entra and Okta write it.
    let out = patch(json!([{ "op": "remove", "path": format!("members[value eq \"{id}\"]") }]));
    let (s, _, v) = i.send(&key, "PATCH", &group, out).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(role().await, "member");
    let (_, _, v) = i
        .send(
            &key,
            "PATCH",
            &group,
            patch(json!([{ "op": "add", "path": "members", "value": member }])),
        )
        .await;
    assert_eq!(v["members"][0]["value"], id.as_str());
    assert_eq!(role().await, "guest");
    let (s, _, _) = i.send(&key, "DELETE", &group, Value::Null).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(role().await, "member");
}

#[tokio::test]
async fn nobody_gives_by_a_group_what_they_cannot_give_by_hand() {
    let i = instance(&[ON, ("BRAGNAN_FEATURE_CUSTOM_ROLES", "on")]).await;
    let ada = i.ada().await;
    let (s, v) = i.groups(&ada, &[("Chiefs", "owner")]).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{v}");
    for (list, why) in [
        (
            json!([{ "name": " ", "role_id": i.provided("guest").await }]),
            "required",
        ),
        (
            json!([{ "name": "a", "role_id": i.provided("guest").await },
                { "name": "A", "role_id": i.provided("member").await }]),
            "duplicate",
        ),
    ] {
        let (_, _, v) = i
            .send(&ada, "PUT", "/admin/directory/groups", json!({ "groups": list }))
            .await;
        assert_eq!(code(&v), ("name", why));
    }

    // Bob manages people and nothing else: an administrator is above him.
    let key = i.key(&ada).await;
    let mut bob = grace();
    bob["userName"] = "bob".into();
    bob["emails"][0]["value"] = "bob@example.test".into();
    i.send(&key, "POST", "/scim/v2/Users", bob).await;
    let id = i.id_of("bob@example.test").await;
    let (s, _, v) = i
        .send(
            &ada,
            "POST",
            "/admin/roles",
            json!({ "name": "People", "capabilities": ["ask", "write", "people"] }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let given = json!({ "role_id": v["id"] });
    i.send(&ada, "PUT", &format!("/admin/users/{id}/role"), given)
        .await;
    let tenant: Uuid = sqlx::query_scalar("SELECT tenant_id FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(i.db.system())
        .await
        .unwrap();
    let mut tx = i.db.system().begin().await.unwrap();
    let session = bragnan_identity::session::issue_in(
        &mut tx,
        tenant,
        id,
        bragnan_identity::SessionKind::Mobile,
        time::Duration::hours(1),
        &Default::default(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let bob = As::Key(session.token.expose().clone());
    let (s, v) = i.groups(&bob, &[("Chiefs", "administrator")]).await;
    assert!(s.is_client_error(), "{s}: {v}");
    let (s, v) = i.groups(&ada, &[("Chiefs", "administrator")]).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    // Nor does he take away what others wrote above him.
    let (s, v) = i.groups(&bob, &[]).await;
    assert!(s.is_client_error(), "{s}: {v}");

    // A key does what Bob may do, and stops with his right.
    let his = i.key(&bob).await;
    assert_eq!(
        i.send(&his, "GET", "/scim/v2/Users", Value::Null).await.0,
        StatusCode::OK
    );
    give_role(&i.db, id, "member").await;
    assert_eq!(
        i.send(&his, "GET", "/scim/v2/Users", Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (_, _, v) = i.send(&ada, "GET", "/admin/directory", Value::Null).await;
    assert_eq!(v["key"]["stopped"], true);
}

// ── The settings ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn the_settings_are_tried_before_they_are_saved() {
    let ldap = company();
    let address = serve(ldap).await;
    let i = instance(&[]).await;
    let ada = i.ada().await;
    let put = async |unit: &str, values: Value| {
        i.send(
            &ada,
            "PUT",
            &format!("/admin/settings/{unit}"),
            json!({ "values": values, "password": PASSWORD }),
        )
        .await
    };
    let directory = |password: &str, base: &str| {
        json!({ "url": address, "encryption": "none", "base_dn": base,
                "bind_dn": "cn=reader,dc=example,dc=test", "bind_password": password })
    };
    let (_, _, v) = put("ldap", directory("wrong", BASE)).await;
    assert_eq!(code(&v), ("bind_dn", "refused"), "{v}");
    let (s, _, v) = put("ldap", directory("read only", BASE)).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v["saml_answers"], "http://localhost:3000/api/v1/auth/saml/acs",
        "what the form shows"
    );

    let (_, _, v) = put("saml", json!({ "metadata": "<nothing/>" })).await;
    assert_eq!(code(&v), ("metadata", "invalid"));
    let (_, _, v) = put("saml", json!({ "name": "Example ID" })).await;
    assert_eq!(code(&v), ("metadata_url", "required"));
    let xml = metadata(&provider("id.example.test")).replace('\n', "\r\n");
    let (s, _, v) = put("saml", json!({ "metadata": xml, "name": "Example ID" })).await;
    assert_eq!(s, StatusCode::OK, "{v}");
}
