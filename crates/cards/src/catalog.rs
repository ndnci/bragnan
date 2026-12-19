//! What each issuer is, can do and needs, as the person sees it before connecting one. The names
//! of fields are keys: the web app words them in each language.

use serde::Serialize;

use crate::Kind;

/// A credential the person types when connecting an issuer.
#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
#[schema(as = CardIssuerField)]
pub struct Field {
    /// The key it is kept under, and its label's key in the web app.
    pub key: &'static str,
    /// Hidden while typed and never shown again.
    pub secret: bool,
    pub optional: bool,
    /// Several lines (a key in PEM).
    pub multiline: bool,
    /// Only asked for the sandbox.
    pub sandbox_only: bool,
}

const fn field(key: &'static str, secret: bool) -> Field {
    Field {
        key,
        secret,
        optional: false,
        multiline: false,
        sandbox_only: false,
    }
}

/// What an issuer's cards and API allow.
#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
#[schema(as = CardIssuerCapabilities)]
pub struct Capabilities {
    /// The issuer gives the card's number and code to Bragnan, which fills the checkout. Without
    /// it, the person fills the card in from the issuer's app.
    pub reveals_number: bool,
    /// The card stops after one payment on its own.
    pub single_use: bool,
    /// The person approves each new card in the issuer's app (strong customer authentication).
    pub approval_per_card: bool,
    /// The person allows Bragnan on the issuer's site (OAuth) after typing the app's credentials.
    pub sign_in: bool,
    /// The issuer has a sandbox where nothing is paid.
    pub sandbox: bool,
}

/// Who an issuer is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = CardIssuerAudience)]
pub enum Audience {
    /// Personal accounts.
    Personal,
    /// Personal and business accounts.
    Both,
    /// Business accounts only: not for personal spending.
    Business,
}

#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
#[schema(as = CardIssuerEntry)]
pub struct Entry {
    pub kind: Kind,
    pub name: &'static str,
    pub audience: Audience,
    /// Where it works, in words of the issuer's own documentation (ISO country codes or regions).
    pub regions: &'static [&'static str],
    /// The currencies its cards are made in.
    pub currencies: &'static [&'static str],
    pub fields: &'static [Field],
    pub capabilities: Capabilities,
    /// Where the person makes the credentials.
    pub credentials_url: &'static str,
    /// The issuer's API documentation.
    pub docs_url: &'static str,
    #[serde(skip)]
    pub api_live: &'static str,
    #[serde(skip)]
    pub api_sandbox: Option<&'static str>,
    #[serde(skip)]
    pub web_live: Option<&'static str>,
    #[serde(skip)]
    pub web_sandbox: Option<&'static str>,
}

const BUNQ_FIELDS: &[Field] = &[field("api_key", true)];
const PRIVACY_FIELDS: &[Field] = &[field("api_key", true)];
const REVOLUT_FIELDS: &[Field] = &[
    field("api_key", true),
    field("holder", false),
    Field {
        optional: true,
        multiline: true,
        ..field("signing_key", true)
    },
];
const QONTO_FIELDS: &[Field] = &[
    field("client_id", false),
    field("client_secret", true),
    Field {
        sandbox_only: true,
        ..field("staging_token", true)
    },
];
const STRIPE_FIELDS: &[Field] = &[field("secret_key", true), field("cardholder", false)];
const AIRWALLEX_FIELDS: &[Field] = &[
    field("client_id", false),
    field("api_key", true),
    field("cardholder_id", false),
];
const LITHIC_FIELDS: &[Field] = &[field("api_key", true)];

pub static ENTRIES: [Entry; 7] = [
    Entry {
        kind: Kind::Bunq,
        name: "bunq",
        audience: Audience::Both,
        regions: &["EEA"],
        currencies: &["EUR"],
        fields: BUNQ_FIELDS,
        capabilities: Capabilities {
            reveals_number: false,
            single_use: false,
            approval_per_card: false,
            sign_in: false,
            sandbox: true,
        },
        credentials_url: "https://doc.bunq.com/basics/authentication/api-keys",
        docs_url: "https://doc.bunq.com/api-reference/cards/card-debit",
        api_live: "https://api.bunq.com/v1",
        api_sandbox: Some("https://public-api.sandbox.bunq.com/v1"),
        web_live: None,
        web_sandbox: None,
    },
    Entry {
        kind: Kind::Privacy,
        name: "Privacy.com",
        audience: Audience::Personal,
        regions: &["US"],
        currencies: &["USD"],
        fields: PRIVACY_FIELDS,
        capabilities: Capabilities {
            reveals_number: true,
            single_use: true,
            approval_per_card: false,
            sign_in: false,
            sandbox: true,
        },
        credentials_url: "https://app.privacy.com/api",
        docs_url: "https://developers.privacy.com/docs/cards",
        api_live: "https://api.privacy.com/v1",
        api_sandbox: Some("https://sandbox.privacy.com/v1"),
        web_live: None,
        web_sandbox: None,
    },
    Entry {
        kind: Kind::RevolutBusiness,
        name: "Revolut Business",
        audience: Audience::Business,
        regions: &["UK", "EEA", "US"],
        currencies: &["EUR", "GBP", "USD"],
        fields: REVOLUT_FIELDS,
        capabilities: Capabilities {
            reveals_number: true,
            single_use: false,
            approval_per_card: false,
            sign_in: false,
            sandbox: true,
        },
        credentials_url: "https://developer.revolut.com/docs/guides/api-console/create-key",
        docs_url: "https://developer.revolut.com/docs/business/create-card",
        api_live: "https://b2b.revolut.com/api/1.0",
        api_sandbox: Some("https://sandbox-b2b.revolut.com/api/1.0"),
        web_live: None,
        web_sandbox: None,
    },
    Entry {
        kind: Kind::Qonto,
        name: "Qonto",
        audience: Audience::Business,
        regions: &["FR", "DE", "IT", "ES"],
        currencies: &["EUR"],
        fields: QONTO_FIELDS,
        capabilities: Capabilities {
            reveals_number: false,
            single_use: false,
            approval_per_card: true,
            sign_in: true,
            sandbox: true,
        },
        credentials_url: "https://docs.qonto.com/guides/developer-portal/create-oauth-app",
        docs_url: "https://docs.qonto.com/api-reference/business-api/cards/create-a-card",
        api_live: "https://thirdparty.qonto.com",
        api_sandbox: Some("https://thirdparty-sandbox.staging.qonto.co"),
        web_live: Some("https://oauth.qonto.com"),
        web_sandbox: Some("https://oauth-sandbox.staging.qonto.co"),
    },
    Entry {
        kind: Kind::StripeIssuing,
        name: "Stripe Issuing",
        audience: Audience::Business,
        regions: &["US", "UK", "EEA"],
        currencies: &["USD", "EUR", "GBP"],
        fields: STRIPE_FIELDS,
        capabilities: Capabilities {
            reveals_number: true,
            single_use: true,
            approval_per_card: false,
            sign_in: false,
            sandbox: true,
        },
        credentials_url: "https://docs.stripe.com/keys",
        docs_url: "https://docs.stripe.com/issuing/cards/virtual",
        // The key says whether it is a test key: one address for both.
        api_live: "https://api.stripe.com",
        api_sandbox: None,
        web_live: None,
        web_sandbox: None,
    },
    Entry {
        kind: Kind::Airwallex,
        name: "Airwallex",
        audience: Audience::Business,
        regions: &["AU", "CA", "EU", "HK", "NZ", "SG", "UK", "US"],
        currencies: &["USD", "EUR", "GBP", "AUD", "CAD", "HKD", "NZD", "SGD"],
        fields: AIRWALLEX_FIELDS,
        capabilities: Capabilities {
            reveals_number: true,
            single_use: true,
            approval_per_card: false,
            sign_in: false,
            sandbox: true,
        },
        credentials_url: "https://www.airwallex.com/docs/developer-tools/api/manage-api-keys",
        docs_url: "https://www.airwallex.com/docs/issuing/create-cards",
        api_live: "https://api.airwallex.com",
        api_sandbox: Some("https://api.sandbox.airwallex.com"),
        web_live: None,
        web_sandbox: None,
    },
    Entry {
        kind: Kind::Lithic,
        name: "Lithic",
        audience: Audience::Business,
        regions: &["US"],
        currencies: &["USD"],
        fields: LITHIC_FIELDS,
        capabilities: Capabilities {
            reveals_number: true,
            single_use: true,
            approval_per_card: false,
            sign_in: false,
            sandbox: true,
        },
        credentials_url: "https://docs.lithic.com/docs/get-api-key",
        docs_url: "https://docs.lithic.com/docs/cards",
        api_live: "https://api.lithic.com",
        api_sandbox: Some("https://sandbox.lithic.com"),
        web_live: None,
        web_sandbox: None,
    },
];

pub fn entry(kind: Kind) -> &'static Entry {
    ENTRIES.iter().find(|e| e.kind == kind).unwrap_or(&ENTRIES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_issuer_has_one_entry_with_https_addresses() {
        for kind in Kind::ALL {
            let e = entry(kind);
            assert_eq!(e.kind, kind);
            assert_eq!(ENTRIES.iter().filter(|x| x.kind == kind).count(), 1);
            for url in [
                Some(e.api_live),
                e.api_sandbox,
                e.web_live,
                e.web_sandbox,
                Some(e.credentials_url),
                Some(e.docs_url),
            ]
            .into_iter()
            .flatten()
            {
                assert!(url.starts_with("https://"), "{url}");
            }
            assert!(!e.fields.is_empty());
            assert_eq!(e.capabilities.sign_in, e.web_live.is_some(), "{kind:?}");
        }
    }
}
