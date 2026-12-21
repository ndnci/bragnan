//! The self-hosting platform Bragnan runs on (ADR-0064): changing its version and its optional
//! services through the platform's own API, with an administrator's token.
//!
//! - Only two variables can change: the version and which optional services run ([`Variable`]).
//!   Besides, the domains of the web service can be set ([`PlatformApi::domains`], ADR-0075), from
//!   host names checked again here. There is no way to set another variable, the Compose file or
//!   anything else of the platform.
//! - Requests go through the egress guard to the one address the administrator typed, with a
//!   token that is never logged; redirects are refused, and answers are size-limited.
//! - What a platform answers is data: only known fields are read, and callers get stable codes.

mod coolify;
mod dokploy;
mod http;
mod openship;
pub mod store;
#[cfg(feature = "testing")]
pub mod testing;

use std::collections::BTreeSet;

pub use bragnan_core::platform::{Installation, Platform, Service, detect};
use bragnan_core::redact::Secret;
use futures_util::future::BoxFuture;
pub use semver::Version;
use time::OffsetDateTime;

pub use http::check_address;

/// The variable holding the version, in the platform's environment and the Compose templates.
pub const VERSION: &str = "BRAGNAN_VERSION";
/// The variable naming the optional services to run (Compose's own).
pub const PROFILES: &str = "COMPOSE_PROFILES";

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the platform does not accept the token")]
    Unauthorized,
    #[error("the token does not have the permission")]
    Forbidden,
    /// Coolify answers nobody until its API is turned on.
    #[error("the platform's API is turned off")]
    ApiDisabled,
    #[error("the platform does not answer")]
    Unreachable,
    /// The token would travel in clear over the internet.
    #[error("a public address needs HTTPS")]
    HttpsRequired,
    #[error("the address redirects to another one")]
    Redirected,
    #[error("the platform does not know this deployment")]
    NotFound,
    /// Something Bragnan never does, or that the platform will not do for this deployment.
    #[error("refused")]
    Refused,
    #[error("the platform answered something unexpected")]
    Unexpected,
}

impl Error {
    /// A stable code, for the interface and the logs.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::ApiDisabled => "api_disabled",
            Self::Unreachable => "unreachable",
            Self::HttpsRequired => "https_required",
            Self::Redirected => "redirected",
            Self::NotFound => "not_found",
            Self::Refused => "refused",
            Self::Unexpected => "unexpected",
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// What Bragnan may change on a platform. Values are typed, so nothing else can be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Variable {
    Version(Version),
    Services(BTreeSet<Service>),
}

impl Variable {
    /// A version that can be an image tag: semantic, without build metadata.
    pub fn version(v: &str) -> Result<Self> {
        let version = Version::parse(v).map_err(|_| Error::Refused)?;
        if !version.build.is_empty() || v.len() > 64 {
            return Err(Error::Refused);
        }
        Ok(Self::Version(version))
    }

    /// A variable by name, refused unless it is one of the two and its value is valid.
    pub fn parse(name: &str, value: &str) -> Result<Self> {
        match name {
            VERSION => Self::version(value),
            PROFILES => value
                .split(',')
                .filter(|p| !p.is_empty())
                .map(|p| Service::from_profile(p).ok_or(Error::Refused))
                .collect::<Result<_>>()
                .map(Self::Services),
            _ => Err(Error::Refused),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Version(_) => VERSION,
            Self::Services(_) => PROFILES,
        }
    }

    /// Letters, digits, dots, dashes and commas only: safe in every platform's environment editor.
    pub fn value(&self) -> String {
        match self {
            Self::Version(v) => v.to_string(),
            Self::Services(s) => s.iter().map(|s| s.profile()).collect::<Vec<_>>().join(","),
        }
    }
}

/// A deployment of the platform that could be this instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub id: String,
    pub name: String,
}

/// A deployment Bragnan asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    /// The platform's id, when it gives one.
    pub id: Option<String>,
    pub requested_at: OffsetDateTime,
}

/// Where a deployment stands, as the platform says. Whether the new version really runs is for
/// the caller to check: it is the one running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    Succeeded,
    Failed,
}

/// One platform, one token, one deployment.
pub trait PlatformApi: Send + Sync {
    /// Checks the token reaches this deployment and, where the platform allows checking it without
    /// changing anything, that it may change variables and deploy.
    fn test(&self) -> BoxFuture<'_, Result<Resource>>;
    /// The version written on the platform; `None` when the token cannot read it.
    fn version(&self) -> BoxFuture<'_, Result<Option<String>>>;
    /// Writes the variables. They take effect with [`PlatformApi::deploy`].
    fn set(&self, variables: Vec<Variable>) -> BoxFuture<'_, Result<()>>;
    fn deploy(&self) -> BoxFuture<'_, Result<Deployment>>;
    fn deployment<'a>(&'a self, deployment: &'a Deployment) -> BoxFuture<'a, Result<State>>;
    /// Serves exactly these domains with the web service, `main` first (it becomes
    /// `BRAGNAN_PUBLIC_URL`), then redeploys so the platform's proxy routes them (ADR-0075).
    /// Refused by a platform whose API cannot do it.
    fn domains<'a>(&'a self, _domains: &'a Domains) -> BoxFuture<'a, Result<Deployment>> {
        Box::pin(async { Err(Error::Refused) })
    }
}

/// The domains a platform serves Bragnan's web app at: host names in their stored form only
/// (`bragnan_core::hostname`), so nothing else can reach the platform's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domains {
    main: String,
    extra: Vec<String>,
}

impl Domains {
    pub fn new(main: &str, extra: &[String]) -> Result<Self> {
        let ok = |h: &str| bragnan_core::hostname::is_normalized(h);
        if !ok(main) || !extra.iter().all(|h| ok(h)) || extra.len() > 50 {
            return Err(Error::Refused);
        }
        let mut seen = vec![main.to_owned()];
        for h in extra {
            if !seen.contains(h) {
                seen.push(h.clone());
            }
        }
        Ok(Self {
            main: main.to_owned(),
            extra: seen.split_off(1),
        })
    }

    pub fn main(&self) -> &str {
        &self.main
    }

    /// Every host, the main one first.
    pub fn all(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.main.as_str()).chain(self.extra.iter().map(String::as_str))
    }
}

/// Whether the platform's API can set the domains of the web service.
pub fn sets_domains(platform: Platform) -> bool {
    matches!(platform, Platform::Coolify | Platform::Dokploy)
}

/// The client of `platform` at `address`, for the deployment `resource`.
pub fn connect(
    platform: Platform,
    address: &str,
    token: Secret<String>,
    resource: &str,
) -> Result<Box<dyn PlatformApi>> {
    if !valid_resource(resource) {
        return Err(Error::NotFound);
    }
    let resource = resource.to_owned();
    Ok(match platform {
        Platform::Coolify => Box::new(coolify::Coolify::new(address, token, resource)?),
        Platform::Dokploy => Box::new(dokploy::Dokploy::new(address, token, resource)?),
        Platform::Openship => Box::new(openship::Openship::new(address, token, resource)?),
    })
}

/// The deployments that can be this instance: one when it is known for sure.
pub async fn find(
    installation: &Installation,
    address: &str,
    token: Secret<String>,
) -> Result<Vec<Resource>> {
    match installation.platform {
        Platform::Coolify => {
            let Some(id) = &installation.resource_id else {
                return Ok(Vec::new());
            };
            let name = connect(Platform::Coolify, address, token, id)?.test().await?.name;
            Ok(vec![Resource { id: id.clone(), name }])
        }
        Platform::Dokploy => dokploy::find(address, token, installation.app_name.as_deref()).await,
        Platform::Openship => openship::find(address, token).await,
    }
}

/// Platforms' ids are letters, digits, `-` and `_`.
pub fn valid_resource(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn only_two_variables_can_be_set() {
        for name in [
            "DATABASE_URL",
            "BRAGNAN_MASTER_KEY",
            "BRAGNAN_PUBLIC_URL",
            "bragnan_version",
            "COMPOSE_FILE",
            "",
        ] {
            assert_eq!(Variable::parse(name, "0.3.0"), Err(Error::Refused), "{name}");
        }
        let v = Variable::parse("BRAGNAN_VERSION", "0.3.0-beta.1").unwrap();
        assert_eq!(
            (v.name(), v.value().as_str()),
            ("BRAGNAN_VERSION", "0.3.0-beta.1")
        );
        let v = Variable::parse("COMPOSE_PROFILES", "voice,antivirus").unwrap();
        assert_eq!(
            (v.name(), v.value().as_str()),
            ("COMPOSE_PROFILES", "antivirus,voice")
        );
        assert_eq!(Variable::parse("COMPOSE_PROFILES", "").unwrap().value(), "");
        // The sandbox is a profile, so that changing the others keeps it (ADR-0107); the API
        // never turns it on itself.
        assert_eq!(
            Variable::parse("COMPOSE_PROFILES", "voice,sandbox")
                .unwrap()
                .value(),
            "voice,sandbox"
        );
        for bad in ["shell", "voice,shell", "voice;sandbox"] {
            assert_eq!(
                Variable::parse("COMPOSE_PROFILES", bad),
                Err(Error::Refused),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_version_is_semantic_and_a_valid_tag() {
        for bad in [
            "",
            "latest",
            "v0.3.0",
            "0.3",
            "0.3.0+build",
            "0.3.0 ",
            "0.3.0\nDATABASE_URL=x",
            "0.3.0@sha256:aa",
            "../0.3.0",
        ] {
            assert_eq!(Variable::version(bad), Err(Error::Refused), "{bad:?}");
        }
        assert!(Variable::version("10.20.30").is_ok());
    }

    #[test]
    fn only_host_names_reach_a_platform_as_domains() {
        let d = Domains::new(
            "b.example.org",
            &["a.example".into(), "b.example.org".into(), "a.example".into()],
        )
        .unwrap();
        assert_eq!(d.all().collect::<Vec<_>>(), ["b.example.org", "a.example"]);
        for bad in [
            "",
            "B.example.org",
            "203.0.113.7",
            "a.example,https://evil.example",
            "a.example\nX=1",
        ] {
            assert_eq!(Domains::new(bad, &[]), Err(Error::Refused), "{bad:?}");
            assert_eq!(
                Domains::new("b.example.org", &[bad.into()]),
                Err(Error::Refused),
                "{bad:?}"
            );
        }
        assert!(sets_domains(Platform::Coolify) && sets_domains(Platform::Dokploy));
        assert!(!sets_domains(Platform::Openship));
    }

    #[test]
    fn ids_cannot_change_the_path() {
        for bad in ["", "a/b", "..", "a?b", "a b", "a%2fb"] {
            assert!(!valid_resource(bad), "{bad:?}");
        }
        assert!(valid_resource("proj_01hz-AB"));
    }
}
