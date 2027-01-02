use bragnan_agent::hub::EventHub;
use bragnan_agent::tools::Registry;
use bragnan_vault::Envelope;
use std::{sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

use bragnan_core::config::Config;
use bragnan_db::Db;
use bragnan_queue::Queue;

use crate::ratelimit::RateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub db: Db,
    pub queue: Queue,
    pub auth_limiter: Arc<RateLimiter>,
    /// Who guessed too many passwords and waits, and the check against robots (ADR-0278). Kept when settings change.
    pub guard: Arc<crate::sign_in_guard::Guard>,
    pub robot_checks: Arc<crate::robot_check::RobotChecks>,
    /// Every API request, per client address (`BRAGNAN_API_RATE_LIMIT`); `None` when off.
    pub api_limiter: Option<Arc<RateLimiter>>,
    /// Checks of the connected services of a person: each one reaches another server.
    pub mcp_limiter: Arc<RateLimiter>,
    /// Tool calls from app interfaces, per user and app.
    pub app_call_limiter: Arc<RateLimiter>,
    /// The question "is this a verified domain?" (ADR-0075), per name and as a whole: Caddy asks it
    /// before every certificate it would get.
    pub domain_name_limiter: Arc<RateLimiter>,
    pub domains_limiter: Arc<RateLimiter>,
    /// What still calls a former main domain (ADR-0265).
    pub other_domains: Arc<crate::other_domain::OtherDomains>,
    /// Live run notifications (one LISTEN connection per process).
    pub hub: EventHub,
    /// Vault envelope (master keyring loaded from BRAGNAN_MASTER_KEY_FILE at startup).
    pub envelope: Envelope,
    /// The service that keeps the tunnels of the ways out open (ADR-0137).
    pub tunnels: Option<bragnan_ways_out::Tunnels>,
    /// Tools the agents can use (same registry as the worker), for My Bragnan → Permissions.
    pub tools: Registry,
    /// The instance's embedder (memory search), rebuilt when the settings change.
    pub embedders: bragnan_agent::memory::Embedders,
    /// File storage backends (local disk and S3-compatible stores).
    pub files: Arc<bragnan_files::Stores>,
    /// Personal drives (ADR-0072).
    pub drives: Arc<bragnan_drives::Service>,
    /// Signs short-lived file URLs (key loaded from the database on first use).
    pub url_signer: Arc<tokio::sync::OnceCell<bragnan_files::links::UrlSigner>>,
    /// Sign-in with an OpenID Connect provider, when configured.
    pub oidc: Option<Arc<bragnan_identity::oidc::Provider>>,
    /// Sign-in with a SAML provider, and with the passwords of an LDAP directory (ADR-0208), when configured.
    pub saml: Option<Arc<bragnan_identity::saml::Provider>>,
    pub ldap: Option<Arc<bragnan_identity::ldap::Directory>>,
    /// HTTP counters for Prometheus (filled only when metrics are on).
    pub metrics: Arc<crate::metrics::HttpMetrics>,
    /// The app sandbox, started on first use (checking packages administrators add).
    pub apps: Arc<std::sync::Mutex<Option<Arc<bragnan_apps::runtime::Runtime>>>>,
    /// The chat apps this instance has set up.
    pub chats: bragnan_channels::Clients,
    /// The instance's outgoing email, from the environment or set by an administrator.
    pub outgoing: bragnan_notify::outgoing::Outgoing,
    /// OAuth sign-in for email and MCP servers (C-005).
    pub oauth: bragnan_oauth::Clients,
    /// Calendar services (ADR-0071): where Google and Graph are, and private CalDAV origins.
    pub calendar: bragnan_calendar::Settings,
    /// Bank accounts (ADR-0216): where their services are.
    pub bank: bragnan_bank::Settings,
    /// GitHub (ADR-0078): where it is, and this instance's public address.
    pub github: bragnan_github::Settings,
    /// The code sandbox, when configured (MCP servers that run as a program are checked there).
    pub sandbox: Option<bragnan_sandbox::client::SandboxClient>,
    /// The instance's voice service, when configured (ADR-0031).
    pub voice: Option<bragnan_agent::voice_local::LocalVoice>,
    /// The models that run on this server, when that part is installed (ADR-0087).
    pub local_models: Option<bragnan_agent::local_models::LocalModels>,
    /// The manager the installer set up (ADR-0063): it updates, backs up and adds the optional
    /// parts. `None` on other installs.
    pub manager: Option<bragnan_manager::ManagerClient>,
    /// What this machine uses, when no manager reads it (ADR-0124).
    pub usage: Arc<bragnan_manager::usage::Usage>,
    /// The subscription of a hosted instance, as last read (ADR-0148).
    pub hosting: Arc<crate::hosting::Reader>,
    /// The weather of the places people put on their pages, as last read.
    pub weather: Arc<crate::weather::Reader>,
    /// What the sites people follow publish, as last read.
    pub news: Arc<bragnan_agent::news::Reader>,
    /// What currencies are worth, as last read.
    pub rates: Arc<crate::rates::Reader>,
    /// The addresses people look for, to put them on the map of a page.
    pub places: Arc<bragnan_agent::tools::places::PlaceFinder>,
    /// The emails not read yet, as last read (`routes::mail::unread`).
    pub unread_mail: Arc<crate::routes::mail::LastUnread>,
    /// Addresses on the instance's own domain, through Relaynest (ADR-0074).
    pub addresses: bragnan_addresses::Addresses,
    /// Where keys for the vendors' own APIs (OpenAI, Anthropic...) are tested instead: a stand-in
    /// service on loopback, set only by tests. `None` in every running instance.
    pub model_stand_in: Option<String>,
    /// What whoever runs the server set, which wins over the settings saved in the app (ADR-0083).
    pub environment: bragnan_settings::Environment,
    /// The server this state answers for, told to read its settings again when they change.
    pub live: std::sync::Weak<crate::live::Live>,
}

impl AppState {
    pub fn app_runtime(&self) -> Result<Arc<bragnan_apps::runtime::Runtime>, bragnan_core::Error> {
        let mut slot = self.apps.lock().map_err(|_| {
            bragnan_core::Error::new(bragnan_core::ErrorKind::Internal, "app sandbox unavailable")
        })?;
        if let Some(rt) = slot.as_ref() {
            return Ok(rt.clone());
        }
        let rt = Arc::new(
            bragnan_apps::runtime::Runtime::new()
                .map_err(|e| bragnan_core::Error::new(bragnan_core::ErrorKind::Internal, e.to_string()))?
                .with_apps_dir(self.cfg.apps.data_dir.clone()),
        );
        *slot = Some(rt.clone());
        Ok(rt)
    }

    pub fn new(cfg: Config, db: Db, envelope: Envelope) -> Self {
        bragnan_vault::issuers::start(&cfg.public_url, cfg.card_issuers_url.as_deref());
        let files = bragnan_files::Stores::new(envelope.clone(), cfg.storage_dir.clone());
        let set = Configured::new(&cfg, &envelope, &files);
        Self {
            queue: Queue::new(db.clone()),
            hub: EventHub::spawn(db.system().clone(), CancellationToken::new()),
            chats: set.chats.with_db(db.clone()),
            tools: set.tools,
            outgoing: set.outgoing,
            oauth: set.oauth,
            calendar: set.calendar,
            bank: bragnan_bank::Settings::from_config(&cfg),
            drives: set.drives,
            oidc: set.oidc,
            saml: set.saml,
            ldap: set.ldap,
            api_limiter: set.api_limiter,
            github: bragnan_github::Settings::from_config(&cfg),
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(&cfg),
            voice: bragnan_agent::voice_local::LocalVoice::from_config(&cfg),
            local_models: bragnan_agent::local_models::LocalModels::from_config(&cfg, envelope.clone()),
            manager: bragnan_manager::ManagerClient::from_config(&cfg),
            tunnels: bragnan_ways_out::Tunnels::from_config(&cfg),
            usage: Arc::default(),
            hosting: Arc::default(),
            weather: Arc::default(),
            news: Arc::default(),
            rates: Arc::default(),
            places: Arc::new(bragnan_agent::tools::places::PlaceFinder::new(
                &cfg.research_sources,
            )),
            unread_mail: Arc::default(),
            addresses: bragnan_addresses::Addresses::from_config(&cfg),
            model_stand_in: None,
            embedders: bragnan_agent::memory::Embedders::from_config(&cfg, envelope.clone()).in_the_worker(),
            files,
            url_signer: Arc::new(tokio::sync::OnceCell::new()),
            envelope,
            db,
            // 10 attempts per 5 minutes per (ip, route) — generous for humans, slow for brute force.
            auth_limiter: Arc::new(RateLimiter::new(10, Duration::from_secs(300))),
            guard: Arc::default(),
            robot_checks: Arc::default(),
            // Enough to connect a few services and mend their addresses in one go.
            mcp_limiter: Arc::new(RateLimiter::new(30, Duration::from_secs(300))),
            app_call_limiter: Arc::new(RateLimiter::new(60, Duration::from_secs(60))),
            domain_name_limiter: Arc::new(RateLimiter::new(20, Duration::from_secs(60))),
            domains_limiter: Arc::new(RateLimiter::new(600, Duration::from_secs(60))),
            other_domains: Arc::default(),
            metrics: Arc::default(),
            apps: Arc::default(),
            environment: bragnan_settings::Environment::default(),
            live: std::sync::Weak::new(),
            cfg: Arc::new(cfg),
        }
    }

    /// The same process with other settings (ADR-0083): what an administrator can change in the
    /// app is made again, everything else (the database, live events, counters, caches) is kept.
    pub fn reconfigured(&self, cfg: Config) -> Self {
        let set = Configured::new(&cfg, &self.envelope, &self.files);
        let same_rate = cfg.api_rate_limit == self.cfg.api_rate_limit;
        Self {
            chats: set.chats.with_db(self.queue.db().clone()),
            tools: set.tools,
            outgoing: set.outgoing,
            oauth: set.oauth,
            calendar: set.calendar,
            bank: bragnan_bank::Settings::from_config(&cfg),
            drives: set.drives,
            oidc: set.oidc,
            saml: set.saml,
            ldap: set.ldap,
            // The browser that was chosen, the limits: it holds them.
            sandbox: bragnan_sandbox::client::SandboxClient::from_config(&cfg),
            api_limiter: if same_rate {
                self.api_limiter.clone()
            } else {
                set.api_limiter
            },
            cfg: Arc::new(cfg),
            ..self.clone()
        }
    }
}

/// What depends on settings an administrator can change in the app.
struct Configured {
    chats: bragnan_channels::Clients,
    tools: Registry,
    outgoing: bragnan_notify::outgoing::Outgoing,
    oauth: bragnan_oauth::Clients,
    calendar: bragnan_calendar::Settings,
    drives: Arc<bragnan_drives::Service>,
    oidc: Option<Arc<bragnan_identity::oidc::Provider>>,
    saml: Option<Arc<bragnan_identity::saml::Provider>>,
    ldap: Option<Arc<bragnan_identity::ldap::Directory>>,
    api_limiter: Option<Arc<RateLimiter>>,
}

impl Configured {
    fn new(cfg: &Config, envelope: &Envelope, files: &Arc<bragnan_files::Stores>) -> Self {
        // Connected password managers on private networks (ADR-0048), as for live imports.
        bragnan_vault::sources::allow_private_origins(cfg.vault_import_private.clone());
        let oauth = bragnan_oauth::Clients::from_config(cfg);
        // Models that answer through a sign-in (a ChatGPT plan) renew their tokens with these rules.
        bragnan_agent::providers::set_sign_in_clients(oauth.clone());
        bragnan_ways_out::set_tunnels(bragnan_ways_out::Tunnels::from_config(cfg));
        let drives = bragnan_drives::Service::from_config(cfg, envelope.clone());
        let calendar = bragnan_calendar::Settings::from_config(cfg);
        let chats = bragnan_channels::Clients::from_config(cfg).unwrap_or_else(|e| {
            tracing::error!(error = %e, "chat apps unavailable");
            bragnan_channels::Clients::default()
        });
        Self {
            tools: Registry::builtin()
                .with_files(files.clone(), None)
                .with_file_writing(
                    files.clone(),
                    bragnan_files::Limits {
                        default_quota: cfg.files.default_quota_bytes,
                        scanning: cfg.files.clamav_addr.is_some(),
                    },
                )
                .with_tunnels(bragnan_ways_out::Tunnels::from_config(cfg))
                .with_web(
                    &cfg.research_sources,
                    bragnan_agent::tools::documents::Documents::listed_only(),
                )
                .with_teaching(&cfg.teaching)
                .with_media(bragnan_agent::tools::media::MediaAccess::from_config(
                    cfg,
                    files.clone(),
                ))
                .with_drives(drives.clone(), files.clone())
                .with_computers(&bragnan_agent::tools::computer::ComputerAccess {
                    stores: files.clone(),
                    limits: bragnan_files::Limits {
                        default_quota: cfg.files.default_quota_bytes,
                        scanning: cfg.files.clamav_addr.is_some(),
                    },
                })
                .with_old_server(&bragnan_agent::imports::remote::Access::from_config(
                    cfg,
                    envelope.clone(),
                    files.clone(),
                ))
                .with_mail(bragnan_mail::Settings {
                    private_hosts: cfg.mail_private_hosts.clone(),
                    oauth: oauth.clone(),
                    out: None,
                })
                .with_calendar(calendar.clone())
                .with_apis(std::sync::Arc::new(cfg.api_private.clone()))
                .with_service_events(bragnan_agent::tools::mcp::McpAccess {
                    private_origins: std::sync::Arc::new(cfg.mcp_private.clone()),
                    oauth: oauth.clone(),
                    ..Default::default()
                })
                .with_mcp_servers(bragnan_agent::tools::mcp::McpAccess {
                    private_origins: std::sync::Arc::new(cfg.mcp_private.clone()),
                    oauth: oauth.clone(),
                    agents: cfg.features.has(bragnan_mcp::a2a::FEATURE),
                    ..Default::default()
                })
                .with_github(bragnan_github::Settings::from_config(cfg))
                .with_addresses(bragnan_addresses::Addresses::from_config(cfg))
                .with_sandbox(bragnan_sandbox::client::SandboxClient::from_config(cfg))
                .with_browser(bragnan_agent::tools::browser::BrowserAccess::from_config(
                    cfg,
                    files.clone(),
                ))
                .with_workshop(bragnan_agent::tools::workshop::WorkshopAccess::from_config(
                    cfg,
                    files.clone(),
                ))
                .with_instance_settings(bragnan_settings::Environment::default())
                .with_feature_requests()
                .with_setup(bragnan_agent::feature_requests::Setup::new(cfg, &chats)),
            chats,
            outgoing: bragnan_notify::outgoing::Outgoing::from_config(cfg).unwrap_or_else(|e| {
                tracing::error!(error = %e.message, "outgoing email is unavailable");
                bragnan_notify::outgoing::Outgoing::default()
            }),
            oauth,
            calendar,
            drives,
            oidc: cfg.oidc.clone().map(|o| {
                Arc::new(bragnan_identity::oidc::Provider::new(
                    o,
                    &cfg.public_url,
                    cfg.mode == bragnan_core::config::Mode::Production,
                ))
            }),
            saml: cfg.saml.clone().map(|s| {
                Arc::new(bragnan_identity::saml::Provider::new(
                    s,
                    &cfg.public_url,
                    cfg.mode == bragnan_core::config::Mode::Production,
                ))
            }),
            ldap: cfg
                .ldap
                .clone()
                .map(|l| Arc::new(bragnan_identity::ldap::Directory::new(l))),
            api_limiter: (cfg.api_rate_limit > 0)
                .then(|| Arc::new(RateLimiter::new(cfg.api_rate_limit, Duration::from_secs(60)))),
        }
    }
}
