//! Which self-hosting platform this instance runs on (ADR-0064), read from the environment its
//! template gives it (`deploy/platforms`) or the platform adds to every container.
//!
//! Detection alone changes nothing: it decides whether an administrator is offered to connect
//! Bragnan to the platform, and which steps are shown when it cannot do the work itself.

use serde::{Deserialize, Serialize};

/// The address of each optional service inside the deployment, as the templates name them.
pub const CLAMAV_ADDR: &str = "clamav:3310";
pub const VOICE_URL: &str = "http://voice:8096";
pub const LOCAL_MODELS_URL: &str = "http://models:8080";
pub const SANDBOX_URL: &str = "http://sandbox:8095";
pub const TUNNELS_URL: &str = "http://tunnels:8098";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Coolify,
    Dokploy,
    Openship,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Coolify => "coolify",
            Self::Dokploy => "dokploy",
            Self::Openship => "openship",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "coolify" => Some(Self::Coolify),
            "dokploy" => Some(Self::Dokploy),
            "openship" => Some(Self::Openship),
            _ => None,
        }
    }
}

/// An optional service of the templates, started by the Compose profile of the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Service {
    Antivirus,
    Voice,
    /// Models that run on this server (ADR-0087).
    Models,
    /// The code sandbox (ADR-0107). Turned on by the platform's variable once gVisor is on the
    /// server, never from Bragnan: a change of the others keeps it as it is.
    Sandbox,
    /// The WireGuard and Tailscale tunnels of the ways out (ADR-0137).
    Tunnels,
}

impl Service {
    pub const ALL: [Service; 5] = [
        Service::Antivirus,
        Service::Voice,
        Service::Models,
        Service::Sandbox,
        Service::Tunnels,
    ];

    /// The Compose profile.
    pub fn profile(self) -> &'static str {
        match self {
            Self::Antivirus => "antivirus",
            Self::Voice => "voice",
            Self::Models => "models",
            Self::Sandbox => "sandbox",
            Self::Tunnels => "tunnels",
        }
    }

    pub fn from_profile(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.profile() == s)
    }
}

/// What the environment says about the platform and the template this instance was deployed with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installation {
    pub platform: Platform,
    /// This deployment's id on the platform, when the platform tells its containers (Coolify).
    pub resource_id: Option<String>,
    /// The name Dokploy gave this deployment: its id is found with it.
    pub app_name: Option<String>,
    /// The template takes its version from the `BRAGNAN_VERSION` variable, and which one it has.
    /// Absent: an older template or the all-in-one image, updated by hand.
    pub version: Option<String>,
    /// The Compose profiles that are on, when the template has optional services.
    pub profiles: Option<Vec<String>>,
    /// The template has the service that runs models (ADR-0087): older ones do not, and turning it on
    /// there would change nothing.
    pub offers_models: bool,
    /// The same for the service that keeps tunnels open (ADR-0137).
    pub offers_tunnels: bool,
}

impl Installation {
    /// Whether the platform's API can change this deployment's version.
    pub fn can_update(&self) -> bool {
        // OpenShip has no variables in image names: the image of each service is changed instead.
        self.platform == Platform::Openship || self.version.is_some()
    }

    /// Whether optional services can be turned on and off through `COMPOSE_PROFILES`: the template
    /// has them, and nobody added profiles of their own that a change would lose.
    pub fn can_change_services(&self) -> bool {
        self.can_update()
            && self
                .profiles
                .as_ref()
                .is_some_and(|p| p.iter().all(|p| Service::from_profile(p).is_some()))
    }

    pub fn has(&self, service: Service) -> bool {
        let offered = match service {
            Service::Models => self.offers_models,
            Service::Tunnels => self.offers_tunnels,
            _ => true,
        };
        offered
            && self
                .profiles
                .as_ref()
                .is_some_and(|p| p.iter().any(|p| p == service.profile()))
    }

    /// The optional services that are on.
    pub fn services(&self) -> Vec<Service> {
        Service::ALL.into_iter().filter(|s| self.has(*s)).collect()
    }
}

/// The platform this instance runs on, or `None` (the installer, plain Compose, a computer).
pub fn detect(get: impl Fn(&str) -> Option<String>) -> Option<Installation> {
    let value = |k: &str| get(k).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    // Coolify adds these to every container it runs, whatever the template.
    let coolify_id = value("COOLIFY_RESOURCE_UUID");
    let platform = match value("BRAGNAN_PLATFORM") {
        Some(name) => Platform::parse(&name)?,
        None if coolify_id.is_some() || value("COOLIFY_CONTAINER_NAME").is_some() => Platform::Coolify,
        None => return None,
    };
    let given =
        |keys: [&str; 2]| platform != Platform::Openship && keys.into_iter().any(|k| value(k).is_some());
    Some(Installation {
        platform,
        resource_id: coolify_id.filter(|_| platform == Platform::Coolify),
        app_name: value("BRAGNAN_PLATFORM_APP").filter(|_| platform == Platform::Dokploy),
        version: value("BRAGNAN_VERSION").filter(|_| platform != Platform::Openship),
        profiles: get("BRAGNAN_PLATFORM_SERVICES")
            .filter(|_| platform != Platform::Openship)
            .map(|v| {
                v.split(',')
                    .map(|p| p.trim().to_owned())
                    .filter(|p| !p.is_empty())
                    .collect()
            }),
        offers_models: given(["BRAGNAN_LOCAL_MODELS_TOKEN_FILE", "BRAGNAN_LOCAL_MODELS_TOKEN"]),
        offers_tunnels: given(["BRAGNAN_TUNNELS_TOKEN_FILE", "BRAGNAN_TUNNELS_TOKEN"]),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Option<Installation> {
        detect(|k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| (*v).to_owned()))
    }

    #[test]
    fn nothing_is_detected_without_a_platform() {
        assert_eq!(env(&[]), None);
        // The installer's own variables are not a platform.
        assert_eq!(
            env(&[("BRAGNAN_VERSION", "0.2.0"), ("BRAGNAN_PLATFORM", " ")]),
            None
        );
        assert_eq!(env(&[("BRAGNAN_PLATFORM", "heroku")]), None);
    }

    #[test]
    fn coolify_with_the_template() {
        let i = env(&[
            ("BRAGNAN_PLATFORM", "coolify"),
            ("COOLIFY_RESOURCE_UUID", "h8s4kc0w"),
            ("BRAGNAN_VERSION", "0.2.0"),
            ("BRAGNAN_PLATFORM_SERVICES", ""),
        ])
        .unwrap();
        assert_eq!(i.platform, Platform::Coolify);
        assert_eq!(i.resource_id.as_deref(), Some("h8s4kc0w"));
        assert!(i.can_update());
        assert!(i.can_change_services());
        assert!(i.services().is_empty());
    }

    #[test]
    fn models_run_only_where_the_template_has_their_service() {
        let with = |pairs: &[(&str, &str)]| {
            let base = [
                ("BRAGNAN_PLATFORM", "dokploy"),
                ("BRAGNAN_VERSION", "0.2.0"),
                ("BRAGNAN_PLATFORM_SERVICES", "voice,models"),
            ];
            env(&[&base[..], pairs].concat()).unwrap()
        };
        let old = with(&[]);
        assert!(!old.offers_models);
        assert_eq!(old.services(), [Service::Voice]);
        let new = with(&[(
            "BRAGNAN_LOCAL_MODELS_TOKEN_FILE",
            "/run/secrets/bragnan-models/token",
        )]);
        assert!(new.offers_models);
        assert_eq!(new.services(), [Service::Voice, Service::Models]);
    }

    #[test]
    fn tunnels_run_only_where_the_template_has_their_service() {
        let with = |token: &'static str| {
            env(&[
                ("BRAGNAN_PLATFORM", "coolify"),
                ("BRAGNAN_VERSION", "0.10.0"),
                ("BRAGNAN_PLATFORM_SERVICES", "tunnels"),
                ("BRAGNAN_TUNNELS_TOKEN", token),
            ])
            .unwrap()
        };
        assert!(with("").services().is_empty());
        assert!(with("").can_change_services());
        assert_eq!(with("a token").services(), [Service::Tunnels]);
    }

    #[test]
    fn coolify_without_the_template_is_updated_by_hand() {
        let i = env(&[
            ("COOLIFY_RESOURCE_UUID", "h8s4kc0w"),
            ("COOLIFY_CONTAINER_NAME", "bragnan-h8s4kc0w"),
        ])
        .unwrap();
        assert_eq!(i.platform, Platform::Coolify);
        assert!(!i.can_update());
        assert!(!i.can_change_services());
    }

    #[test]
    fn dokploy_gives_its_name_for_the_deployment() {
        let i = env(&[
            ("BRAGNAN_PLATFORM", "Dokploy"),
            ("BRAGNAN_PLATFORM_APP", "bragnan-web-x1y2z3"),
            ("BRAGNAN_VERSION", "0.2.0"),
            ("BRAGNAN_PLATFORM_SERVICES", "voice, antivirus"),
        ])
        .unwrap();
        assert_eq!(i.platform, Platform::Dokploy);
        assert_eq!(i.app_name.as_deref(), Some("bragnan-web-x1y2z3"));
        assert_eq!(i.services(), [Service::Antivirus, Service::Voice]);
        assert_eq!(i.resource_id, None);
    }

    #[test]
    fn profiles_somebody_added_are_never_lost() {
        let i = env(&[
            ("BRAGNAN_PLATFORM", "dokploy"),
            ("BRAGNAN_VERSION", "0.2.0"),
            ("BRAGNAN_PLATFORM_SERVICES", "voice,backup"),
        ])
        .unwrap();
        assert!(i.has(Service::Voice));
        assert!(i.can_update());
        assert!(!i.can_change_services());
    }

    #[test]
    fn the_sandbox_is_a_service_of_the_template() {
        let i = env(&[
            ("BRAGNAN_PLATFORM", "coolify"),
            ("BRAGNAN_VERSION", "0.6.0"),
            ("BRAGNAN_PLATFORM_SERVICES", "voice,sandbox"),
        ])
        .unwrap();
        assert!(i.has(Service::Sandbox));
        assert!(
            i.can_change_services(),
            "turning it on does not lock the other services"
        );
        assert_eq!(i.services(), vec![Service::Voice, Service::Sandbox]);
    }

    #[test]
    fn openship_changes_images_not_variables() {
        let i = env(&[("BRAGNAN_PLATFORM", "openship")]).unwrap();
        assert!(i.can_update());
        assert!(!i.can_change_services());
        assert_eq!(i.version, None);
    }
}
