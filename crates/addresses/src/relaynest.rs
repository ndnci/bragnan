//! Relaynest's API, as Bragnan uses it (ADR-0074): the mail provider and the domain, then each
//! person's mailbox, identity and aliases, and their messages. Relaynest runs beside the server on
//! the internal network; every call carries the token the installer gave both.

use std::time::Duration;

use bragnan_core::config::Config;
use bragnan_core::redact::Secret;
use bragnan_net::{Policy, Url, reqwest};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

/// Why a call did not succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// Relaynest does not answer, or answered something unexpected.
    Unavailable,
    /// It refused the request: its HTTP status, its error code and the field, if any.
    Refused {
        status: u16,
        code: String,
        field: Option<String>,
    },
}

impl CallError {
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Refused { code, .. } => Some(code),
            Self::Unavailable => None,
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Refused { status, .. } => Some(*status),
            Self::Unavailable => None,
        }
    }
}

/// One setting of a mail provider, as Relaynest describes it.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all(deserialize = "camelCase"))]
#[schema(as = MailProviderField)]
pub struct ConfigField {
    pub key: String,
    /// string, number, boolean, select or secret.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub default: Option<Value>,
    #[serde(default)]
    pub options: Option<Vec<FieldOption>>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = MailProviderFieldOption)]
pub struct FieldOption {
    pub value: String,
    pub label: String,
}

/// A mail provider Relaynest can send through.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all(deserialize = "camelCase"))]
#[schema(as = MailProvider)]
pub struct ProviderDefinition {
    pub key: String,
    pub display_name: String,
    #[serde(default)]
    pub docs_url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub config_fields: Vec<ConfigField>,
    #[serde(default)]
    pub secret_fields: Vec<String>,
}

/// A DNS record the domain needs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
#[serde(rename_all(deserialize = "camelCase"))]
#[schema(as = MailDnsRecord)]
pub struct DnsRecord {
    /// TXT, CNAME or MX.
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub priority: Option<u16>,
    /// verification, dkim, spf, dmarc, mx, mail_from_mx, mail_from_spf, return_path, tracking, other.
    pub purpose: String,
    #[serde(default)]
    pub required: bool,
    /// For SPF: what has to be in the record (`include:…`), which may hold other mechanisms.
    #[serde(default)]
    pub spf_mechanism: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Domain {
    pub id: Uuid,
    pub name: String,
    /// pending, verifying, verified or failed.
    pub status: String,
    #[serde(default)]
    pub records: Vec<DnsRecord>,
}

/// A message, as listed.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: Uuid,
    /// inbound or outbound.
    pub direction: String,
    pub status: String,
    #[serde(default)]
    pub mailbox_id: Option<Uuid>,
    #[serde(default)]
    pub identity_id: Option<Uuid>,
    #[serde(default)]
    pub subject: Option<String>,
    #[serde(default)]
    pub from_address: Option<String>,
    #[serde(default)]
    pub from_name: Option<String>,
    #[serde(default)]
    pub snippet: Option<String>,
    #[serde(default)]
    pub has_attachments: bool,
    #[serde(default)]
    pub is_read: bool,
    #[serde(default)]
    pub received_at: Option<String>,
    #[serde(default)]
    pub sent_at: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub to: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipient {
    pub kind: String,
    pub address: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub filename: String,
    #[serde(default)]
    pub size_bytes: Option<u64>,
}

/// A message, read.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    #[serde(flatten)]
    pub summary: Summary,
    #[serde(default)]
    pub text_body: Option<String>,
    #[serde(default)]
    pub recipients: Vec<Recipient>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Page {
    pub data: Vec<Summary>,
    pub meta: PageMeta,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageMeta {
    pub total: u64,
    pub current_page: u64,
    pub last_page: u64,
}

#[derive(Debug, Clone, Deserialize)]
struct Created {
    id: Uuid,
}

/// What Bragnan sends.
#[derive(Debug, Clone, Serialize)]
pub struct Outgoing<'a> {
    pub identity_id: Uuid,
    pub from: &'a str,
    pub to: &'a [String],
    pub subject: &'a str,
    pub text: &'a str,
}

#[derive(Clone)]
pub struct Relaynest {
    url: Url,
    token: Secret<String>,
}

const TIMEOUT: Duration = Duration::from_secs(30);

impl Relaynest {
    pub fn from_config(cfg: &Config) -> Option<Self> {
        let r = cfg.relaynest.as_ref()?;
        Some(Self {
            url: bragnan_net::validate_url(&r.url).ok()?,
            token: r.token.clone(),
        })
    }

    /// For tests and stand-ins.
    pub fn new(url: &str, token: &str) -> Option<Self> {
        Some(Self {
            url: bragnan_net::validate_url(url).ok()?,
            token: Secret::new(token.to_owned()),
        })
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
        idempotency_key: Option<&str>,
    ) -> Result<T, CallError> {
        let url = self.url.join(path).map_err(|_| CallError::Unavailable)?;
        // Set by the installer, on the internal network.
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, TIMEOUT)
            .await
            .map_err(|_| CallError::Unavailable)?;
        let mut req = client
            .request(method, url)
            .bearer_auth(self.token.expose())
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(k) = idempotency_key {
            req = req.header("idempotency-key", k);
        }
        if let Some(b) = body {
            req = req.json(&b);
        }
        let res = req.send().await.map_err(|e| {
            tracing::warn!(error = %e, "Relaynest does not answer");
            CallError::Unavailable
        })?;
        let status = res.status();
        let bytes = res.bytes().await.map_err(|_| CallError::Unavailable)?;
        if status.is_success() {
            let body = if bytes.is_empty() {
                b"null".as_slice()
            } else {
                &bytes
            };
            return serde_json::from_slice(body).map_err(|e| {
                tracing::warn!(error = %e, "unexpected answer from Relaynest");
                CallError::Unavailable
            });
        }
        if status.is_server_error() || status == reqwest::StatusCode::UNAUTHORIZED {
            tracing::warn!(%status, "Relaynest failed");
            return Err(CallError::Unavailable);
        }
        let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let first = &v["errors"][0];
        Err(CallError::Refused {
            status: status.as_u16(),
            code: first["code"].as_str().unwrap_or("refused").to_owned(),
            field: first["field"].as_str().map(str::to_owned),
        })
    }

    /// Whether Relaynest answers with this token.
    pub async fn ping(&self) -> bool {
        self.call::<Value>(reqwest::Method::GET, "/api/v1/token/self", None, None)
            .await
            .is_ok()
    }

    pub async fn providers(&self) -> Result<Vec<ProviderDefinition>, CallError> {
        self.call(
            reqwest::Method::GET,
            "/api/v1/provider-definitions?kind=email",
            None,
            None,
        )
        .await
    }

    /// Adds the mail provider; its settings go to Relaynest, which keeps the secret ones encrypted.
    pub async fn add_provider(&self, key: &str, name: &str, config: &Value) -> Result<Uuid, CallError> {
        let body =
            json!({ "kind": "email", "providerKey": key, "name": name, "config": config, "isDefault": true });
        let c: Created = self
            .call(reqwest::Method::POST, "/api/v1/providers", Some(body), None)
            .await?;
        Ok(c.id)
    }

    pub async fn remove_provider(&self, id: Uuid) -> Result<(), CallError> {
        self.call::<Value>(
            reqwest::Method::DELETE,
            &format!("/api/v1/providers/{id}"),
            None,
            None,
        )
        .await
        .map(|_| ())
    }

    pub async fn add_domain(&self, name: &str, provider: Uuid, receiving: bool) -> Result<Domain, CallError> {
        let body = json!({
            "name": name,
            "emailProviderId": provider,
            "receivingProviderId": if receiving { Some(provider) } else { None },
            "receivingEnabled": receiving,
        });
        self.call(reqwest::Method::POST, "/api/v1/domains", Some(body), None)
            .await
    }

    pub async fn domain(&self, id: Uuid) -> Result<Domain, CallError> {
        self.call(reqwest::Method::GET, &format!("/api/v1/domains/{id}"), None, None)
            .await
    }

    /// Asks Relaynest (and through it the provider) to check the domain again.
    pub async fn check_domain(&self, id: Uuid) -> Result<Domain, CallError> {
        self.call(
            reqwest::Method::POST,
            &format!("/api/v1/domains/{id}/check"),
            None,
            None,
        )
        .await
    }

    pub async fn add_mailbox(&self, name: &str) -> Result<Uuid, CallError> {
        let c: Created = self
            .call(
                reqwest::Method::POST,
                "/api/v1/mailboxes",
                Some(json!({ "name": name })),
                None,
            )
            .await?;
        Ok(c.id)
    }

    pub async fn remove_mailbox(&self, id: Uuid) -> Result<(), CallError> {
        self.call::<Value>(
            reqwest::Method::DELETE,
            &format!("/api/v1/mailboxes/{id}"),
            None,
            None,
        )
        .await
        .map(|_| ())
    }

    pub async fn add_identity(
        &self,
        address: &str,
        display_name: Option<&str>,
        mailbox: Uuid,
    ) -> Result<Uuid, CallError> {
        let body = json!({ "address": address, "displayName": display_name, "mode": "send_receive", "mailboxId": mailbox });
        let c: Created = self
            .call(reqwest::Method::POST, "/api/v1/identities", Some(body), None)
            .await?;
        Ok(c.id)
    }

    pub async fn remove_identity(&self, id: Uuid) -> Result<(), CallError> {
        self.call::<Value>(
            reqwest::Method::DELETE,
            &format!("/api/v1/identities/{id}"),
            None,
            None,
        )
        .await
        .map(|_| ())
    }

    /// An alias delivering to the person's mailbox, usable as a sender; `expires_at` makes it
    /// temporary (RFC 3339).
    pub async fn add_alias(
        &self,
        address: &str,
        identity: Uuid,
        mailbox: Uuid,
        expires_at: Option<&str>,
    ) -> Result<Uuid, CallError> {
        let body = json!({ "address": address, "identityId": identity, "mailboxId": mailbox, "expiresAt": expires_at });
        let c: Created = self
            .call(reqwest::Method::POST, "/api/v1/aliases", Some(body), None)
            .await?;
        Ok(c.id)
    }

    pub async fn remove_alias(&self, id: Uuid) -> Result<(), CallError> {
        self.call::<Value>(
            reqwest::Method::DELETE,
            &format!("/api/v1/aliases/{id}"),
            None,
            None,
        )
        .await
        .map(|_| ())
    }

    pub async fn messages(&self, mailbox: Uuid, page: u32) -> Result<Page, CallError> {
        self.call(
            reqwest::Method::GET,
            &format!("/api/v1/messages?mailboxId={mailbox}&page={page}&perPage=25"),
            None,
            None,
        )
        .await
    }

    pub async fn message(&self, id: Uuid) -> Result<Detail, CallError> {
        self.call(
            reqwest::Method::GET,
            &format!("/api/v1/messages/{id}"),
            None,
            None,
        )
        .await
    }

    /// Queues a message; the same key never sends twice.
    pub async fn send(&self, out: &Outgoing<'_>, idempotency_key: &str) -> Result<Summary, CallError> {
        let body = json!({
            "identityId": out.identity_id, "from": out.from, "to": out.to,
            "subject": out.subject, "text": out.text,
        });
        self.call(
            reqwest::Method::POST,
            "/api/v1/messages/send",
            Some(body),
            Some(idempotency_key),
        )
        .await
    }

    /// Passes a mail provider's call on to Relaynest's webhooks (incoming mail and delivery
    /// events), which check its signature. `rest` is what follows `/api/webhooks/`.
    pub async fn forward_webhook(
        &self,
        rest: &str,
        query: Option<&str>,
        headers: &reqwest::header::HeaderMap,
        body: Vec<u8>,
    ) -> Result<(u16, Option<String>, Vec<u8>), CallError> {
        let plain = !rest.is_empty()
            && rest.len() <= 200
            && !rest.contains("..")
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_'));
        if !plain {
            return Err(CallError::Refused {
                status: 404,
                code: "not_found".into(),
                field: None,
            });
        }
        let mut path = format!("/api/webhooks/{rest}");
        if let Some(q) = query.filter(|q| q.len() <= 2048) {
            path.push('?');
            path.push_str(q);
        }
        let url = self.url.join(&path).map_err(|_| CallError::Unavailable)?;
        let client = bragnan_net::client_for(&url, Policy::AllowPrivate, TIMEOUT)
            .await
            .map_err(|_| CallError::Unavailable)?;
        let mut req = client.post(url).body(body);
        for (name, value) in headers {
            // Hop-by-hop headers stay here, and so do Bragnan's own sign-in and cookies.
            if !matches!(
                name.as_str(),
                "host"
                    | "connection"
                    | "content-length"
                    | "transfer-encoding"
                    | "cookie"
                    | "authorization"
                    | "keep-alive"
                    | "upgrade"
                    | "te"
                    | "trailer"
                    | "proxy-authorization"
            ) {
                req = req.header(name, value);
            }
        }
        let res = req.send().await.map_err(|_| CallError::Unavailable)?;
        let status = res.status().as_u16();
        let kind = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let bytes = res.bytes().await.map_err(|_| CallError::Unavailable)?;
        Ok((status, kind, bytes.to_vec()))
    }
}
