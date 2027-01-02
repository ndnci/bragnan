//! Every setting of the instance that can be changed in the app. One table: what the interface
//! shows, what is saved and what the configuration reads all come from it.
//!
//! What is not here stays in the environment on purpose: what is needed before the database (its
//! address, the master key, the mode, the listeners), what decides what is trusted to run on the
//! server (the sandbox, the neighbouring services, the key updates are signed with) and what only
//! tests and proxies move (the addresses of services).

use bragnan_core::access::Capability;
use bragnan_core::config::{AutoMode, Dictation, PeopleFound};
use bragnan_core::{accents, features, layouts};
use serde::Serialize;

/// The screen a setting is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(as = InstanceSettingsGroupId)]
pub enum Group {
    /// The services people sign in to for their email, calendars and drives.
    Services,
    /// Single sign-on.
    SignIn,
    /// Chat apps and notifications on phones.
    Messaging,
    /// Sizes, how long things are kept, and how much is accepted.
    Limits,
    /// What Bragnan may reach and trust.
    Network,
    /// What a request does when a model fails.
    Models,
    /// What the app offers everyone, and how it starts for who chose nothing.
    Features,
}

impl Group {
    pub const ALL: [Group; 7] = [
        Group::Services,
        Group::SignIn,
        Group::Messaging,
        Group::Limits,
        Group::Network,
        Group::Models,
        Group::Features,
    ];

    /// On an instance run by a hosting service, these belong to the host: they cost it space and
    /// work, or open its own network.
    pub fn of_the_host(self) -> bool {
        matches!(self, Group::SignIn | Group::Limits | Group::Network)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    /// Sealed, and never shown again.
    Secret,
    Toggle,
    Choice(&'static [&'static str]),
    /// An arrangement of the home screen: one of the list, or one the administrators made (ADR-0259).
    Layout,
    Number {
        min: u64,
        max: u64,
        /// Zero is accepted too, and means "no limit".
        zero: bool,
    },
    /// A number that may have a part (processors), its bounds in tenths.
    Decimal {
        min: u64,
        max: u64,
    },
    /// One per line; kept separated by commas, as in the environment.
    List,
    /// A text of many lines that a service gives: a certificate, the description of a provider.
    Long,
}

#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub name: &'static str,
    /// The variable it stands for.
    pub variable: &'static str,
    /// The variable holding the path of a file with it, for secrets.
    pub file: Option<&'static str>,
    pub kind: Kind,
    /// What applies when nobody set it, when that is a fixed value.
    pub default: Option<&'static str>,
    pub required: bool,
    /// It only means something for these values of another field of the unit: with any other, it is
    /// neither asked for nor kept.
    pub when: Option<When>,
}

/// The field that decides, and the values it has to have.
#[derive(Debug, Clone, Copy)]
pub struct When {
    pub field: &'static str,
    pub is: &'static [&'static str],
}

/// What accepting a change the assistant proposes does (ADR-0140).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Accept {
    /// It is applied at once.
    Apply,
    /// The same, after a recent sign-in or the password.
    Password,
    /// Its screen opens with what was proposed filled in: a key is typed there, by the person.
    Screen,
    /// It is never proposed: the assistant gives the way to its screen and nothing else.
    Never,
}

#[derive(Debug, Clone, Copy)]
pub struct Unit {
    pub id: &'static str,
    pub group: Group,
    /// Who can sign in, or what can be reached: asks for the password again.
    pub sensitive: bool,
    /// The field saying whom the secrets were given for: they are asked again when it changes, so
    /// that they never go anywhere else.
    pub anchor: Option<&'static str>,
    pub fields: &'static [Field],
}

impl Unit {
    /// What a role needs to see and change it; `instance_option_capability` says the same in the
    /// database (ADR-0096).
    pub fn capability(&self) -> Capability {
        match self.group {
            Group::Services | Group::Messaging => Capability::Connections,
            Group::Models => Capability::Models,
            Group::Features => Capability::Features,
            Group::SignIn | Group::Limits | Group::Network => Capability::Server,
        }
    }

    /// Whether the assistant can change it once the person agreed (ADR-0111): what its screen changes
    /// without the password, a key or a check with another service. It gives the way to the others.
    pub fn from_chat(&self) -> bool {
        !self.sensitive
            && self.accept() == Accept::Apply
            && matches!(self.group, Group::Limits | Group::Models | Group::Features)
            && self.fields.iter().all(|f| f.kind != Kind::Secret)
    }

    /// What accepting a proposal to change it does (ADR-0140). A setting that is not named here opens its
    /// screen: applying one at once is a choice, made here.
    pub fn accept(&self) -> Accept {
        if let Some(f) = self.feature() {
            return if f.sensitive {
                Accept::Screen
            } else {
                Accept::Apply
            };
        }
        match self.id {
            // Who signs in, whose code is trusted, who is believed about where a visitor comes from, whose
            // pages show inside an answer, and whether anyone may have the server call an address: a page
            // the assistant read must not even be able to have it filled in.
            "oidc" | "saml" | "ldap" | "robot_check" | "app_registries" | "app_publishers"
            | "trusted_proxies" | "webhooks" | "sandbox_machines" | "video_sites" => Accept::Never,
            // What Bragnan may reach on the private network, and when its own version changes.
            // How many wrong passwords are accepted, and how long a code opens the terminal of the server.
            "sign_in_tries"
            | "server_terminal_code"
            | "private_mail"
            | "private_calendars"
            | "private_apis"
            | "private_mcp"
            | "private_vaults"
            | "private_ssh"
            | "update_channel"
            | "auto_updates" => Accept::Password,
            "max_upload" | "storage_quota" | "trash" | "usage_detail" | "session" | "device" | "api_rate"
            | "push_contact" | "backups" | "model_retries" | "model_failover" | "learning" | "topics"
            | "private_hours" | "private_listed" | "wake_phrase" | "request_limits" | "research"
            | "go_on_alone" | "compaction" | "memory_by_itself" | "thinking" | "papers" | "mobile_push"
            | "sandbox_programs" | "sandbox_workshops" | "sandbox_builds" | "browser_engine"
            | "home_layout" | "instance_accent" | "people_found" | "helpers_browser" => Accept::Apply,
            _ => Accept::Screen,
        }
    }

    /// The feature it turns on, when it is the switch of one (ADR-0157).
    pub fn feature(&self) -> Option<&'static features::Feature> {
        self.id.strip_prefix(features::SETTING).and_then(features::get)
    }

    pub fn field(&self, name: &str) -> Option<&'static Field> {
        self.fields.iter().find(|f| f.name == name)
    }
}

pub fn unit(id: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.id == id)
}

/// The unit and the field a variable belongs to.
pub fn of_variable(variable: &str) -> Option<(&'static Unit, &'static Field)> {
    UNITS.iter().find_map(|u| {
        u.fields
            .iter()
            .find(|f| f.variable == variable || f.file == Some(variable))
            .map(|f| (u, f))
    })
}

const fn field(name: &'static str, variable: &'static str, kind: Kind) -> Field {
    Field {
        name,
        variable,
        file: None,
        kind,
        default: None,
        required: false,
        when: None,
    }
}

const fn secret(name: &'static str, variable: &'static str, file: &'static str) -> Field {
    Field {
        file: Some(file),
        ..field(name, variable, Kind::Secret)
    }
}

impl Field {
    const fn or(self, default: &'static str) -> Field {
        Field {
            default: Some(default),
            ..self
        }
    }
    const fn when(self, field: &'static str, is: &'static [&'static str]) -> Field {
        Field {
            when: Some(When { field, is }),
            ..self
        }
    }
    const fn required(self) -> Field {
        Field {
            required: true,
            ..self
        }
    }
}

const fn service(id: &'static str, fields: &'static [Field]) -> Unit {
    Unit {
        id,
        group: Group::Services,
        sensitive: false,
        anchor: Some("client_id"),
        fields,
    }
}

/// The outside services of the check against robots, which give two keys.
const ROBOT_SERVICES: &[&str] = &["turnstile", "hcaptcha", "recaptcha", "friendly_captcha"];

const fn number(min: u64, max: u64) -> Kind {
    Kind::Number {
        min,
        max,
        zero: false,
    }
}

const fn number_or_none(min: u64, max: u64) -> Kind {
    Kind::Number { min, max, zero: true }
}

/// Bounds in tenths.
const fn tenths(min: u64, max: u64) -> Kind {
    Kind::Decimal { min, max }
}

/// A feature with a switch of its own (ADR-0157): `contracts/features.json` has the rest.
const fn feature(id: &'static str, fields: &'static [Field]) -> Unit {
    alone(id, Group::Features, fields)
}

/// Its only field: the variable, and what applies until somebody chooses.
const fn switch(variable: &'static str, default: &'static str) -> Field {
    field("value", variable, Kind::Choice(&["on", "off"])).or(default)
}

const fn alone(id: &'static str, group: Group, fields: &'static [Field]) -> Unit {
    Unit {
        id,
        group,
        sensitive: matches!(group, Group::Network),
        anchor: None,
        fields,
    }
}

pub const UNITS: &[Unit] = &[
    service(
        "google",
        &[
            field("client_id", "BRAGNAN_OAUTH_GOOGLE_CLIENT_ID", Kind::Text).required(),
            secret(
                "client_secret",
                "BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET",
                "BRAGNAN_OAUTH_GOOGLE_CLIENT_SECRET_FILE",
            )
            .required(),
            field(
                "drive_access",
                "BRAGNAN_OAUTH_GOOGLE_DRIVE_ACCESS",
                Kind::Choice(&["file", "full"]),
            )
            .or("file"),
        ],
    ),
    service(
        "microsoft",
        &[
            field("client_id", "BRAGNAN_OAUTH_MICROSOFT_CLIENT_ID", Kind::Text).required(),
            secret(
                "client_secret",
                "BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET",
                "BRAGNAN_OAUTH_MICROSOFT_CLIENT_SECRET_FILE",
            )
            .required(),
            field("tenant", "BRAGNAN_OAUTH_MICROSOFT_TENANT", Kind::Text).or("common"),
        ],
    ),
    service(
        "dropbox",
        &[
            field("client_id", "BRAGNAN_OAUTH_DROPBOX_CLIENT_ID", Kind::Text).required(),
            secret(
                "client_secret",
                "BRAGNAN_OAUTH_DROPBOX_CLIENT_SECRET",
                "BRAGNAN_OAUTH_DROPBOX_CLIENT_SECRET_FILE",
            )
            .required(),
        ],
    ),
    Unit {
        id: "sign_in_tries",
        group: Group::SignIn,
        sensitive: true,
        anchor: None,
        fields: &[
            field("tries", "BRAGNAN_SIGN_IN_TRIES", number(3, 100)).or("10"),
            field("minutes", "BRAGNAN_SIGN_IN_WAIT_MINUTES", number(1, 1440)).or("5"),
        ],
    },
    // How long a code of the authenticator app is good for other terminals of the server (ADR-0284). The manager never
    // goes past the last one, whatever this says.
    Unit {
        id: "server_terminal_code",
        group: Group::Limits,
        sensitive: true,
        anchor: None,
        fields: &[field(
            "minutes",
            "BRAGNAN_SERVER_TERMINAL_CODE_MINUTES",
            Kind::Choice(&["0", "15", "60", "240", "480"]),
        )
        .or("60")],
    },
    Unit {
        id: "robot_check",
        group: Group::SignIn,
        sensitive: true,
        // The secret key was given by one service, for one site key.
        anchor: Some("site_key"),
        fields: &[
            field(
                "service",
                "BRAGNAN_ROBOT_CHECK",
                Kind::Choice(&[
                    "off",
                    "own",
                    "turnstile",
                    "hcaptcha",
                    "recaptcha",
                    "friendly_captcha",
                ]),
            )
            .or("off"),
            field(
                "when",
                "BRAGNAN_ROBOT_CHECK_WHEN",
                Kind::Choice(&["after_failures", "always"]),
            )
            .or("after_failures"),
            field("site_key", "BRAGNAN_ROBOT_CHECK_SITE_KEY", Kind::Text)
                .required()
                .when("service", ROBOT_SERVICES),
            secret(
                "secret",
                "BRAGNAN_ROBOT_CHECK_SECRET",
                "BRAGNAN_ROBOT_CHECK_SECRET_FILE",
            )
            .required()
            .when("service", ROBOT_SERVICES),
        ],
    },
    Unit {
        id: "oidc",
        group: Group::SignIn,
        sensitive: true,
        anchor: Some("issuer"),
        fields: &[
            field("issuer", "BRAGNAN_OIDC_ISSUER", Kind::Text).required(),
            field("client_id", "BRAGNAN_OIDC_CLIENT_ID", Kind::Text).required(),
            secret(
                "client_secret",
                "BRAGNAN_OIDC_CLIENT_SECRET",
                "BRAGNAN_OIDC_CLIENT_SECRET_FILE",
            ),
            field("name", "BRAGNAN_OIDC_NAME", Kind::Text).or("single sign-on"),
            field("scopes", "BRAGNAN_OIDC_SCOPES", Kind::Text).or("openid email profile"),
            field("groups_claim", "BRAGNAN_OIDC_GROUPS_CLAIM", Kind::Text).or("groups"),
            field("link_by_email", "BRAGNAN_OIDC_LINK_BY_EMAIL", Kind::Toggle).or("false"),
            field("create_accounts", "BRAGNAN_OIDC_CREATE_ACCOUNTS", Kind::Toggle).or("false"),
        ],
    },
    Unit {
        id: "saml",
        group: Group::SignIn,
        sensitive: true,
        // It has no secret of its own: the provider signs, and Bragnan only checks.
        anchor: None,
        fields: &[
            field("metadata_url", "BRAGNAN_SAML_METADATA_URL", Kind::Text),
            Field {
                file: Some("BRAGNAN_SAML_METADATA_FILE"),
                ..field("metadata", "BRAGNAN_SAML_METADATA", Kind::Long)
            },
            field("name", "BRAGNAN_SAML_NAME", Kind::Text).or("single sign-on"),
            field("link_by_email", "BRAGNAN_SAML_LINK_BY_EMAIL", Kind::Toggle).or("false"),
            field("create_accounts", "BRAGNAN_SAML_CREATE_ACCOUNTS", Kind::Toggle).or("false"),
        ],
    },
    Unit {
        id: "ldap",
        group: Group::SignIn,
        sensitive: true,
        anchor: Some("url"),
        fields: &[
            field("url", "BRAGNAN_LDAP_URL", Kind::Text).required(),
            field(
                "encryption",
                "BRAGNAN_LDAP_ENCRYPTION",
                Kind::Choice(&["tls", "none"]),
            )
            .or("tls"),
            field("base_dn", "BRAGNAN_LDAP_BASE_DN", Kind::Text).required(),
            field("bind_dn", "BRAGNAN_LDAP_BIND_DN", Kind::Text),
            secret(
                "bind_password",
                "BRAGNAN_LDAP_BIND_PASSWORD",
                "BRAGNAN_LDAP_BIND_PASSWORD_FILE",
            ),
            field("filter", "BRAGNAN_LDAP_FILTER", Kind::Text).or(bragnan_core::config::LDAP_FILTER),
            Field {
                file: Some("BRAGNAN_LDAP_CA_CERTIFICATE_FILE"),
                ..field("ca_certificate", "BRAGNAN_LDAP_CA_CERTIFICATE", Kind::Long)
            },
            field("name", "BRAGNAN_LDAP_NAME", Kind::Text).or("LDAP"),
            field("link_by_email", "BRAGNAN_LDAP_LINK_BY_EMAIL", Kind::Toggle).or("false"),
            field("create_accounts", "BRAGNAN_LDAP_CREATE_ACCOUNTS", Kind::Toggle).or("false"),
        ],
    },
    Unit {
        id: "telegram",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[
            secret(
                "bot_token",
                "BRAGNAN_TELEGRAM_BOT_TOKEN",
                "BRAGNAN_TELEGRAM_BOT_TOKEN_FILE",
            )
            .required(),
            secret(
                "webhook_secret",
                "BRAGNAN_TELEGRAM_WEBHOOK_SECRET",
                "BRAGNAN_TELEGRAM_WEBHOOK_SECRET_FILE",
            ),
            field("topics", "BRAGNAN_TELEGRAM_TOPICS", Kind::Toggle),
        ],
    },
    Unit {
        id: "whatsapp",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("phone_number_id"),
        fields: &[
            field("phone_number_id", "BRAGNAN_WHATSAPP_PHONE_NUMBER_ID", Kind::Text).required(),
            secret(
                "access_token",
                "BRAGNAN_WHATSAPP_ACCESS_TOKEN",
                "BRAGNAN_WHATSAPP_ACCESS_TOKEN_FILE",
            )
            .required(),
            secret(
                "app_secret",
                "BRAGNAN_WHATSAPP_APP_SECRET",
                "BRAGNAN_WHATSAPP_APP_SECRET_FILE",
            )
            .required(),
            secret(
                "verify_token",
                "BRAGNAN_WHATSAPP_VERIFY_TOKEN",
                "BRAGNAN_WHATSAPP_VERIFY_TOKEN_FILE",
            )
            .required(),
            field("number", "BRAGNAN_WHATSAPP_NUMBER", Kind::Text),
            field("template", "BRAGNAN_WHATSAPP_TEMPLATE", Kind::Text),
        ],
    },
    Unit {
        id: "discord",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[secret(
            "bot_token",
            "BRAGNAN_DISCORD_BOT_TOKEN",
            "BRAGNAN_DISCORD_BOT_TOKEN_FILE",
        )
        .required()],
    },
    Unit {
        id: "slack",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[
            secret(
                "bot_token",
                "BRAGNAN_SLACK_BOT_TOKEN",
                "BRAGNAN_SLACK_BOT_TOKEN_FILE",
            )
            .required(),
            secret(
                "app_token",
                "BRAGNAN_SLACK_APP_TOKEN",
                "BRAGNAN_SLACK_APP_TOKEN_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "mattermost",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("server_url"),
        fields: &[
            field("server_url", "BRAGNAN_MATTERMOST_URL", Kind::Text).required(),
            secret(
                "bot_token",
                "BRAGNAN_MATTERMOST_BOT_TOKEN",
                "BRAGNAN_MATTERMOST_BOT_TOKEN_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "rocket_chat",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("server_url"),
        fields: &[
            field("server_url", "BRAGNAN_ROCKETCHAT_URL", Kind::Text).required(),
            field("user_id", "BRAGNAN_ROCKETCHAT_USER_ID", Kind::Text).required(),
            secret(
                "token",
                "BRAGNAN_ROCKETCHAT_TOKEN",
                "BRAGNAN_ROCKETCHAT_TOKEN_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "zulip",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("server_url"),
        fields: &[
            field("server_url", "BRAGNAN_ZULIP_URL", Kind::Text).required(),
            field("email", "BRAGNAN_ZULIP_BOT_EMAIL", Kind::Text).required(),
            secret("api_key", "BRAGNAN_ZULIP_API_KEY", "BRAGNAN_ZULIP_API_KEY_FILE").required(),
        ],
    },
    Unit {
        id: "matrix",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("homeserver_url"),
        fields: &[
            field("homeserver_url", "BRAGNAN_MATRIX_HOMESERVER_URL", Kind::Text).required(),
            secret(
                "access_token",
                "BRAGNAN_MATRIX_ACCESS_TOKEN",
                "BRAGNAN_MATRIX_ACCESS_TOKEN_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "teams",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("app_id"),
        fields: &[
            field("app_id", "BRAGNAN_TEAMS_APP_ID", Kind::Text).required(),
            secret(
                "app_password",
                "BRAGNAN_TEAMS_APP_PASSWORD",
                "BRAGNAN_TEAMS_APP_PASSWORD_FILE",
            )
            .required(),
            field("tenant_id", "BRAGNAN_TEAMS_TENANT_ID", Kind::Text).required(),
        ],
    },
    Unit {
        id: "google_chat",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[secret(
            "service_account",
            "BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT",
            "BRAGNAN_GOOGLE_CHAT_SERVICE_ACCOUNT_FILE",
        )
        .required()],
    },
    Unit {
        id: "messenger",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("page_id"),
        fields: &[
            field("page_id", "BRAGNAN_MESSENGER_PAGE_ID", Kind::Text).required(),
            secret(
                "page_token",
                "BRAGNAN_MESSENGER_PAGE_TOKEN",
                "BRAGNAN_MESSENGER_PAGE_TOKEN_FILE",
            )
            .required(),
            secret(
                "app_secret",
                "BRAGNAN_MESSENGER_APP_SECRET",
                "BRAGNAN_MESSENGER_APP_SECRET_FILE",
            )
            .required(),
            secret(
                "verify_token",
                "BRAGNAN_MESSENGER_VERIFY_TOKEN",
                "BRAGNAN_MESSENGER_VERIFY_TOKEN_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "line",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[
            secret(
                "channel_token",
                "BRAGNAN_LINE_CHANNEL_TOKEN",
                "BRAGNAN_LINE_CHANNEL_TOKEN_FILE",
            )
            .required(),
            secret(
                "channel_secret",
                "BRAGNAN_LINE_CHANNEL_SECRET",
                "BRAGNAN_LINE_CHANNEL_SECRET_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "viber",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[secret("token", "BRAGNAN_VIBER_TOKEN", "BRAGNAN_VIBER_TOKEN_FILE").required()],
    },
    Unit {
        id: "sms",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("account_sid"),
        fields: &[
            field("account_sid", "BRAGNAN_TWILIO_ACCOUNT_SID", Kind::Text).required(),
            secret(
                "auth_token",
                "BRAGNAN_TWILIO_AUTH_TOKEN",
                "BRAGNAN_TWILIO_AUTH_TOKEN_FILE",
            )
            .required(),
            field("from", "BRAGNAN_TWILIO_FROM", Kind::Text).required(),
        ],
    },
    Unit {
        id: "signal",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("account"),
        fields: &[
            field("url", "BRAGNAN_SIGNAL_URL", Kind::Text).required(),
            field("account", "BRAGNAN_SIGNAL_ACCOUNT", Kind::Text).required(),
        ],
    },
    Unit {
        id: "irc",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("nick"),
        fields: &[
            field("server", "BRAGNAN_IRC_SERVER", Kind::Text).required(),
            field("port", "BRAGNAN_IRC_PORT", number(1, 65_535)).or("6697"),
            field("nick", "BRAGNAN_IRC_NICK", Kind::Text).required(),
            field("account", "BRAGNAN_IRC_ACCOUNT", Kind::Text),
            secret("password", "BRAGNAN_IRC_PASSWORD", "BRAGNAN_IRC_PASSWORD_FILE").required(),
            field("contact", "BRAGNAN_IRC_CONTACT", Kind::Text).required(),
        ],
    },
    Unit {
        id: "xmpp",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("jid"),
        fields: &[
            field("jid", "BRAGNAN_XMPP_JID", Kind::Text).required(),
            secret("password", "BRAGNAN_XMPP_PASSWORD", "BRAGNAN_XMPP_PASSWORD_FILE").required(),
            field("server", "BRAGNAN_XMPP_SERVER", Kind::Text),
            field("direct_tls", "BRAGNAN_XMPP_DIRECT_TLS", Kind::Toggle).or("false"),
        ],
    },
    Unit {
        id: "nextcloud_talk",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("url"),
        fields: &[
            field("url", "BRAGNAN_NEXTCLOUD_TALK_URL", Kind::Text).required(),
            secret(
                "secret",
                "BRAGNAN_NEXTCLOUD_TALK_SECRET",
                "BRAGNAN_NEXTCLOUD_TALK_SECRET_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "zalo",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[secret("token", "BRAGNAN_ZALO_BOT_TOKEN", "BRAGNAN_ZALO_BOT_TOKEN_FILE").required()],
    },
    Unit {
        id: "feishu",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("app_id"),
        fields: &[
            field("site", "BRAGNAN_FEISHU_SITE", Kind::Choice(&["feishu", "lark"])).or("feishu"),
            field("app_id", "BRAGNAN_FEISHU_APP_ID", Kind::Text).required(),
            secret(
                "app_secret",
                "BRAGNAN_FEISHU_APP_SECRET",
                "BRAGNAN_FEISHU_APP_SECRET_FILE",
            )
            .required(),
            secret(
                "encrypt_key",
                "BRAGNAN_FEISHU_ENCRYPT_KEY",
                "BRAGNAN_FEISHU_ENCRYPT_KEY_FILE",
            )
            .required(),
            secret(
                "verification_token",
                "BRAGNAN_FEISHU_VERIFICATION_TOKEN",
                "BRAGNAN_FEISHU_VERIFICATION_TOKEN_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "wecom",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("bot_id"),
        fields: &[
            field("bot_id", "BRAGNAN_WECOM_BOT_ID", Kind::Text).required(),
            secret(
                "secret",
                "BRAGNAN_WECOM_BOT_SECRET",
                "BRAGNAN_WECOM_BOT_SECRET_FILE",
            )
            .required(),
        ],
    },
    Unit {
        id: "dingtalk",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("client_id"),
        fields: &[
            field("client_id", "BRAGNAN_DINGTALK_CLIENT_ID", Kind::Text).required(),
            secret(
                "client_secret",
                "BRAGNAN_DINGTALK_CLIENT_SECRET",
                "BRAGNAN_DINGTALK_CLIENT_SECRET_FILE",
            )
            .required(),
            field("robot_code", "BRAGNAN_DINGTALK_ROBOT_CODE", Kind::Text),
        ],
    },
    // Apps that only receive notifications (ADR-0106): each person gives their own destination.
    Unit {
        id: "ntfy",
        group: Group::Messaging,
        sensitive: false,
        anchor: Some("url"),
        fields: &[
            field("url", "BRAGNAN_NTFY_URL", Kind::Text).required(),
            secret("token", "BRAGNAN_NTFY_TOKEN", "BRAGNAN_NTFY_TOKEN_FILE"),
        ],
    },
    Unit {
        id: "gotify",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[field("url", "BRAGNAN_GOTIFY_URL", Kind::Text).required()],
    },
    Unit {
        id: "pushover",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[secret(
            "token",
            "BRAGNAN_PUSHOVER_APP_TOKEN",
            "BRAGNAN_PUSHOVER_APP_TOKEN_FILE",
        )
        .required()],
    },
    // What people's addresses may be: asks for the password again.
    Unit {
        id: "webhooks",
        group: Group::Messaging,
        sensitive: true,
        anchor: None,
        fields: &[
            field("enabled", "BRAGNAN_NOTIFY_WEBHOOKS", Kind::Toggle).or("false"),
            field("private", "BRAGNAN_NOTIFY_WEBHOOKS_PRIVATE", Kind::Toggle).or("false"),
        ],
    },
    Unit {
        id: "mobile_push",
        group: Group::Messaging,
        sensitive: false,
        anchor: None,
        fields: &[
            field("service", "BRAGNAN_MOBILE_PUSH", Kind::Choice(&["off", "expo"])).or("off"),
            secret(
                "access_token",
                "BRAGNAN_EXPO_ACCESS_TOKEN",
                "BRAGNAN_EXPO_ACCESS_TOKEN_FILE",
            ),
        ],
    },
    alone(
        "max_upload",
        Group::Limits,
        &[field("value", "BRAGNAN_MAX_UPLOAD_MB", number(1, 102_400)).or("512")],
    ),
    alone(
        "storage_quota",
        Group::Limits,
        &[field(
            "value",
            "BRAGNAN_STORAGE_QUOTA_MB",
            number_or_none(1, 104_857_600),
        )
        .or("10240")],
    ),
    alone(
        "trash",
        Group::Limits,
        &[field("value", "BRAGNAN_TRASH_DAYS", number(1, 3650)).or("30")],
    ),
    alone(
        "usage_detail",
        Group::Limits,
        &[field("value", "BRAGNAN_USAGE_DETAIL_DAYS", number(62, 3650)).or("90")],
    ),
    alone(
        "session",
        Group::Limits,
        &[field("value", "BRAGNAN_SESSION_TTL_HOURS", number(1, 8760)).or("336")],
    ),
    alone(
        "device",
        Group::Limits,
        &[field("value", "BRAGNAN_DEVICE_TTL_DAYS", number(1, 3650)).or("90")],
    ),
    // Under 120 a minute, opening a few screens would already be refused.
    alone(
        "api_rate",
        Group::Limits,
        &[field("value", "BRAGNAN_API_RATE_LIMIT", number_or_none(120, 1_000_000)).or("1200")],
    ),
    alone(
        "push_contact",
        Group::Limits,
        &[field("value", "BRAGNAN_PUSH_CONTACT", Kind::Text)],
    ),
    alone(
        "model_retries",
        Group::Models,
        &[field("value", "BRAGNAN_MODEL_RETRIES", number(0, 10)).or("5")],
    ),
    alone(
        "model_failover",
        Group::Models,
        &[field("value", "BRAGNAN_MODEL_FAILOVER", Kind::Choice(&["on", "off"])).or("on")],
    ),
    alone(
        "learning",
        Group::Models,
        &[field(
            "value",
            "BRAGNAN_LEARNING",
            Kind::Choice(&["mode", "off", "propose", "apply", "all"]),
        )
        .or("mode")],
    ),
    alone(
        "topics",
        Group::Models,
        &[field(
            "value",
            "BRAGNAN_TOPICS",
            Kind::Choice(&["auto", "propose", "off"]),
        )
        .or("auto")],
    ),
    // How the home screen is arranged for who chose nothing (ADR-0156).
    alone(
        "home_layout",
        Group::Features,
        &[field("value", "BRAGNAN_HOME_LAYOUT", Kind::Layout).or(layouts::FIRST)],
    ),
    // The colour of the interface for who chose nothing (ADR-0258).
    alone(
        "instance_accent",
        Group::Features,
        &[field("value", "BRAGNAN_ACCENT", Kind::Choice(accents::ACCENTS)).or(accents::FIRST)],
    ),
    // Whom people find by name when they invite into a shared space (ADR-0302).
    alone(
        "people_found",
        Group::Features,
        &[field("value", "BRAGNAN_PEOPLE_FOUND", Kind::Choice(PeopleFound::ALL)).or("invited")],
    ),
    // The features with a switch of their own, in the order of the contract.
    feature(
        "feature_requests_together",
        &[switch("BRAGNAN_FEATURE_REQUESTS_TOGETHER", "on")],
    ),
    feature(
        "feature_openai_api",
        &[switch("BRAGNAN_FEATURE_OPENAI_API", "off")],
    ),
    feature("feature_scim", &[switch("BRAGNAN_FEATURE_SCIM", "off")]),
    feature(
        "feature_answer_links",
        &[switch("BRAGNAN_FEATURE_ANSWER_LINKS", "on")],
    ),
    feature(
        "feature_offline_copies",
        &[switch("BRAGNAN_FEATURE_OFFLINE_COPIES", "on")],
    ),
    feature("feature_chats", &[switch("BRAGNAN_FEATURE_CHATS", "on")]),
    feature(
        "feature_public_apps",
        &[switch("BRAGNAN_FEATURE_PUBLIC_APPS", "off")],
    ),
    feature(
        "feature_public_pages",
        &[switch("BRAGNAN_FEATURE_PUBLIC_PAGES", "off")],
    ),
    feature(
        "feature_space_threads",
        &[switch("BRAGNAN_FEATURE_SPACE_THREADS", "on")],
    ),
    feature(
        "feature_group_spaces",
        &[switch("BRAGNAN_FEATURE_GROUP_SPACES", "off")],
    ),
    feature(
        "feature_morning_brief",
        &[switch("BRAGNAN_FEATURE_MORNING_BRIEF", "on")],
    ),
    feature(
        "feature_read_scans",
        &[switch("BRAGNAN_FEATURE_READ_SCANS", "on")],
    ),
    feature(
        "feature_kept_folders",
        &[switch("BRAGNAN_FEATURE_KEPT_FOLDERS", "on")],
    ),
    feature(
        "feature_memory_reread",
        &[switch("BRAGNAN_FEATURE_MEMORY_REREAD", "on")],
    ),
    feature(
        "feature_memory_tidy",
        &[switch("BRAGNAN_FEATURE_MEMORY_TIDY", "on")],
    ),
    feature("feature_contacts", &[switch("BRAGNAN_FEATURE_CONTACTS", "on")]),
    feature(
        "feature_bank_accounts",
        &[switch("BRAGNAN_FEATURE_BANK_ACCOUNTS", "off")],
    ),
    feature(
        "feature_health_data",
        &[switch("BRAGNAN_FEATURE_HEALTH_DATA", "off")],
    ),
    feature("feature_drives", &[switch("BRAGNAN_FEATURE_DRIVES", "on")]),
    feature(
        "feature_edit_messages",
        &[switch("BRAGNAN_FEATURE_EDIT_MESSAGES", "on")],
    ),
    feature("feature_thoughts", &[switch("BRAGNAN_FEATURE_THOUGHTS", "on")]),
    feature(
        "feature_self_check",
        &[switch("BRAGNAN_FEATURE_SELF_CHECK", "on")],
    ),
    feature("feature_fast", &[switch("BRAGNAN_FEATURE_FAST", "on")]),
    feature(
        "feature_accept_all",
        &[switch("BRAGNAN_FEATURE_ACCEPT_ALL", "on")],
    ),
    feature("feature_advice", &[switch("BRAGNAN_FEATURE_ADVICE", "on")]),
    feature(
        "feature_compare_models",
        &[switch("BRAGNAN_FEATURE_COMPARE_MODELS", "on")],
    ),
    feature(
        "feature_office_files",
        &[switch("BRAGNAN_FEATURE_OFFICE_FILES", "on")],
    ),
    feature(
        "feature_outside_media",
        &[switch("BRAGNAN_FEATURE_OUTSIDE_MEDIA", "on")],
    ),
    feature(
        "feature_page_embeds",
        &[switch("BRAGNAN_FEATURE_PAGE_EMBEDS", "on")],
    ),
    feature(
        "feature_link_previews",
        &[switch("BRAGNAN_FEATURE_LINK_PREVIEWS", "on")],
    ),
    feature(
        "feature_import_assistant",
        &[switch("BRAGNAN_FEATURE_IMPORT_ASSISTANT", "on")],
    ),
    feature("feature_tables", &[switch("BRAGNAN_FEATURE_TABLES", "on")]),
    feature("feature_pages", &[switch("BRAGNAN_FEATURE_PAGES", "on")]),
    feature(
        "feature_kept_texts",
        &[switch("BRAGNAN_FEATURE_KEPT_TEXTS", "on")],
    ),
    feature("feature_home", &[switch("BRAGNAN_FEATURE_HOME", "on")]),
    feature("feature_weather", &[switch("BRAGNAN_FEATURE_WEATHER", "on")]),
    feature("feature_news", &[switch("BRAGNAN_FEATURE_NEWS", "on")]),
    feature(
        "feature_currency_rates",
        &[switch("BRAGNAN_FEATURE_CURRENCY_RATES", "on")],
    ),
    feature("feature_maps", &[switch("BRAGNAN_FEATURE_MAPS", "on")]),
    feature(
        "feature_tasks_alone",
        &[switch("BRAGNAN_FEATURE_TASKS_ALONE", "on")],
    ),
    feature(
        "feature_automation_care",
        &[switch("BRAGNAN_FEATURE_AUTOMATION_CARE", "on")],
    ),
    feature(
        "feature_tested_code",
        &[switch("BRAGNAN_FEATURE_TESTED_CODE", "on")],
    ),
    feature("feature_goals", &[switch("BRAGNAN_FEATURE_GOALS", "on")]),
    feature(
        "feature_linked_notes",
        &[switch("BRAGNAN_FEATURE_LINKED_NOTES", "on")],
    ),
    feature(
        "feature_write_together",
        &[switch("BRAGNAN_FEATURE_WRITE_TOGETHER", "on")],
    ),
    feature("feature_packs", &[switch("BRAGNAN_FEATURE_PACKS", "on")]),
    feature(
        "feature_mcp_screens",
        &[switch("BRAGNAN_FEATURE_MCP_SCREENS", "on")],
    ),
    feature(
        "feature_interpreter",
        &[switch("BRAGNAN_FEATURE_INTERPRETER", "on")],
    ),
    feature("feature_live_talk", &[switch("BRAGNAN_FEATURE_LIVE_TALK", "off")]),
    feature(
        "feature_talk_sight",
        &[switch("BRAGNAN_FEATURE_TALK_SIGHT", "off")],
    ),
    feature(
        "feature_phone_calls",
        &[switch("BRAGNAN_FEATURE_PHONE_CALLS", "off")],
    ),
    feature(
        "feature_join_calls",
        &[switch("BRAGNAN_FEATURE_JOIN_CALLS", "off")],
    ),
    feature(
        "feature_recordings",
        &[switch("BRAGNAN_FEATURE_RECORDINGS", "on")],
    ),
    feature(
        "feature_your_browser",
        &[switch("BRAGNAN_FEATURE_YOUR_BROWSER", "off")],
    ),
    feature("feature_computers", &[switch("BRAGNAN_FEATURE_COMPUTERS", "on")]),
    feature("feature_ways_out", &[switch("BRAGNAN_FEATURE_WAYS_OUT", "off")]),
    feature(
        "feature_coding_agents",
        &[switch("BRAGNAN_FEATURE_CODING_AGENTS", "off")],
    ),
    feature(
        "feature_demonstrations",
        &[switch("BRAGNAN_FEATURE_DEMONSTRATIONS", "off")],
    ),
    feature(
        "feature_local_models",
        &[switch("BRAGNAN_FEATURE_LOCAL_MODELS", "off")],
    ),
    feature(
        "feature_science_kits",
        &[switch("BRAGNAN_FEATURE_SCIENCE_KITS", "off")],
    ),
    feature("feature_training", &[switch("BRAGNAN_FEATURE_TRAINING", "off")]),
    feature("feature_github", &[switch("BRAGNAN_FEATURE_GITHUB", "off")]),
    feature(
        "feature_outside_agents",
        &[switch("BRAGNAN_FEATURE_OUTSIDE_AGENTS", "off")],
    ),
    feature(
        "feature_virtual_cards",
        &[switch("BRAGNAN_FEATURE_VIRTUAL_CARDS", "off")],
    ),
    feature(
        "feature_single_sign_on",
        &[switch("BRAGNAN_FEATURE_SINGLE_SIGN_ON", "off")],
    ),
    feature(
        "feature_custom_roles",
        &[switch("BRAGNAN_FEATURE_CUSTOM_ROLES", "off")],
    ),
    feature(
        "feature_your_phone",
        &[switch("BRAGNAN_FEATURE_YOUR_PHONE", "on")],
    ),
    feature(
        "feature_phone_widgets",
        &[switch("BRAGNAN_FEATURE_PHONE_WIDGETS", "on")],
    ),
    feature(
        "feature_server_terminal",
        &[switch("BRAGNAN_FEATURE_SERVER_TERMINAL", "off")],
    ),
    feature(
        "feature_security_check",
        &[switch("BRAGNAN_FEATURE_SECURITY_CHECK", "on")],
    ),
    feature(
        "feature_second_opinion",
        &[switch("BRAGNAN_FEATURE_SECOND_OPINION", "on")],
    ),
    feature(
        "feature_own_checks",
        &[switch("BRAGNAN_FEATURE_OWN_CHECKS", "off")],
    ),
    feature("feature_traps", &[switch("BRAGNAN_FEATURE_TRAPS", "on")]),
    feature(
        "feature_trap_reader",
        &[switch("BRAGNAN_FEATURE_TRAP_READER", "off")],
    ),
    // What the memory of each person may spend by itself in a day (ADR-0256).
    alone(
        "memory_by_itself",
        Group::Models,
        &[field("value", "BRAGNAN_MEMORY_DAILY", number_or_none(1, 10_000)).or("20")],
    ),
    // How long a private conversation stays after its last message (ADR-0118).
    alone(
        "private_hours",
        Group::Models,
        &[field(
            "value",
            "BRAGNAN_PRIVATE_HOURS",
            Kind::Choice(&["1", "24", "168", "720"]),
        )
        .or("24")],
    ),
    // Whether private conversations have a card among the others until then.
    alone(
        "private_listed",
        Group::Models,
        &[field("value", "BRAGNAN_PRIVATE_LISTED", Kind::Choice(&["on", "off"])).or("on")],
    ),
    // Whether people may have their devices listen for a phrase (ADR-0146).
    alone(
        "wake_phrase",
        Group::Models,
        &[field("value", "BRAGNAN_WAKE_PHRASE", Kind::Choice(&["on", "off"])).or("on")],
    ),
    // What writes down what people say, for who chose nothing (ADR-0287).
    alone(
        "dictation",
        Group::Models,
        &[
            field("by", "BRAGNAN_DICTATION", Kind::Choice(Dictation::BY)).or("device"),
            field("provider", "BRAGNAN_DICTATION_PROVIDER", Kind::Text)
                .required()
                .when("by", &["provider"]),
            field("model", "BRAGNAN_DICTATION_MODEL", Kind::Text).when("by", &["server", "provider"]),
        ],
    ),
    // What one request may use before it waits for the person (ADR-0098).
    alone(
        "request_limits",
        Group::Models,
        &[
            field("turns", "BRAGNAN_REQUEST_TURNS", number(4, 200)).or("12"),
            field("actions", "BRAGNAN_REQUEST_ACTIONS", number(5, 2000)).or("40"),
            field("ktokens", "BRAGNAN_REQUEST_KTOKENS", number(50, 100_000)).or("400"),
            field("helpers", "BRAGNAN_REQUEST_HELPERS", number(0, 50)).or("3"),
        ],
    ),
    alone(
        "research",
        Group::Models,
        &[
            field(
                "by_agent",
                "BRAGNAN_RESEARCH_BY_AGENT",
                Kind::Choice(&["on", "off"]),
            )
            .or("on"),
            field("turns", "BRAGNAN_RESEARCH_TURNS", number(4, 1000)).or("60"),
            field("actions", "BRAGNAN_RESEARCH_ACTIONS", number(5, 10_000)).or("300"),
            field("ktokens", "BRAGNAN_RESEARCH_KTOKENS", number(50, 1_000_000)).or("4000"),
            field("minutes", "BRAGNAN_RESEARCH_MINUTES", number(5, 10_080)).or("120"),
            field("helpers", "BRAGNAN_RESEARCH_HELPERS", number(0, 200)).or("20"),
            field("at_once", "BRAGNAN_RESEARCH_HELPERS_AT_ONCE", number(1, 50)).or("4"),
        ],
    ),
    // How many times people may let a request go on by itself at the limits above (ADR-0223).
    alone(
        "go_on_alone",
        Group::Models,
        &[field(
            "value",
            "BRAGNAN_GO_ON_ALONE",
            Kind::Choice(&["10", "5", "3", "2", "1", "off"]),
        )
        .or("10")],
    ),
    // From how much the older part of a long conversation, or of a long request, is replaced by notes (ADR-0232).
    alone(
        "compaction",
        Group::Models,
        &[
            field("value", "BRAGNAN_COMPACTION", Kind::Choice(&["on", "off"])).or("on"),
            field("ktokens", "BRAGNAN_COMPACT_AT_KTOKENS", number(10, 1000)).or("60"),
        ],
    ),
    // Whether people may choose how much a request thinks (ADR-0170).
    alone(
        "thinking",
        Group::Models,
        &[field("value", "BRAGNAN_THINKING_CHOICE", Kind::Choice(&["on", "off"])).or("on")],
    ),
    // Where the assistant searches (ADR-0099). The key is asked again when the service changes,
    // so that it never goes to another one.
    Unit {
        id: "web_search",
        group: Group::Services,
        sensitive: false,
        anchor: Some("service"),
        fields: &[
            field(
                "service",
                "BRAGNAN_WEB_SEARCH",
                Kind::Choice(&[
                    "off",
                    "searxng",
                    "brave",
                    "tavily",
                    "exa",
                    "kagi",
                    "firecrawl",
                    "perplexity",
                    "serper",
                ]),
            )
            .or("off")
            .required(),
            field("searxng_url", "BRAGNAN_SEARXNG_URL", Kind::Text).when("service", &["searxng"]),
            secret(
                "api_key",
                "BRAGNAN_WEB_SEARCH_API_KEY",
                "BRAGNAN_WEB_SEARCH_API_KEY_FILE",
            )
            .when(
                "service",
                &[
                    "brave",
                    "tavily",
                    "exa",
                    "kagi",
                    "firecrawl",
                    "perplexity",
                    "serper",
                ],
            )
            .required(),
        ],
    },
    // Where what each request did is sent (ADR-0207). Its keys are asked again when the address changes, so that
    // they never go to another one.
    Unit {
        id: "traces",
        group: Group::Services,
        sensitive: true,
        anchor: Some("url"),
        fields: &[
            field(
                "service",
                "BRAGNAN_TRACES",
                Kind::Choice(&["off", "langfuse", "otlp"]),
            )
            .or("off")
            .required(),
            field("url", "BRAGNAN_TRACES_URL", Kind::Text)
                .when("service", &["langfuse", "otlp"])
                .required(),
            field("project", "BRAGNAN_TRACES_LANGFUSE_PROJECT", Kind::Text)
                .when("service", &["langfuse"])
                .required(),
            secret(
                "langfuse_key",
                "BRAGNAN_TRACES_LANGFUSE_KEY",
                "BRAGNAN_TRACES_LANGFUSE_KEY_FILE",
            )
            .when("service", &["langfuse"])
            .required(),
            field("header", "BRAGNAN_TRACES_HEADER", Kind::Text).when("service", &["otlp"]),
            secret(
                "header_value",
                "BRAGNAN_TRACES_HEADER_VALUE",
                "BRAGNAN_TRACES_HEADER_VALUE_FILE",
            )
            .when("service", &["otlp"]),
        ],
    },
    // Scientific papers (ADR-0099): on without anything, better with the keys an administrator asks
    // each service for. Each key only ever goes to its own service.
    Unit {
        id: "papers",
        group: Group::Services,
        sensitive: false,
        anchor: None,
        fields: &[
            field("service", "BRAGNAN_PAPERS", Kind::Choice(&["on", "off"])).or("on"),
            field("contact", "BRAGNAN_PAPERS_CONTACT", Kind::Text),
            secret(
                "openalex_key",
                "BRAGNAN_OPENALEX_API_KEY",
                "BRAGNAN_OPENALEX_API_KEY_FILE",
            ),
            secret(
                "semantic_scholar_key",
                "BRAGNAN_SEMANTIC_SCHOLAR_API_KEY",
                "BRAGNAN_SEMANTIC_SCHOLAR_API_KEY_FILE",
            ),
        ],
    },
    // Where the assistant looks for places (ADR-0280): the public Photon, unless an administrator has their own.
    alone(
        "places",
        Group::Services,
        &[field("url", "BRAGNAN_PLACES_URL", Kind::Text)],
    ),
    // Where small models are trained on examples (ADR-0114). The key only ever goes to Together AI.
    Unit {
        id: "together",
        group: Group::Services,
        sensitive: false,
        anchor: None,
        fields: &[
            secret(
                "api_key",
                "BRAGNAN_TOGETHER_API_KEY",
                "BRAGNAN_TOGETHER_API_KEY_FILE",
            )
            .required(),
            field("monthly_usd", "BRAGNAN_TOGETHER_MONTHLY_USD", number(1, 100_000)).or("50"),
        ],
    },
    Unit {
        id: "tuning_localai",
        group: Group::Services,
        sensitive: false,
        anchor: Some("server_url"),
        fields: &[
            field("server_url", "BRAGNAN_TUNING_LOCALAI_URL", Kind::Text).required(),
            secret(
                "api_key",
                "BRAGNAN_TUNING_LOCALAI_KEY",
                "BRAGNAN_TUNING_LOCALAI_KEY_FILE",
            ),
        ],
    },
    alone(
        "trusted_proxies",
        Group::Network,
        &[
            field("cloudflare", "BRAGNAN_TRUST_CLOUDFLARE", Kind::Toggle).or("true"),
            field("networks", "BRAGNAN_TRUSTED_PROXIES", Kind::List),
        ],
    ),
    alone(
        "private_mail",
        Group::Network,
        &[field("value", "BRAGNAN_MAIL_PRIVATE_HOSTS", Kind::List)],
    ),
    alone(
        "private_calendars",
        Group::Network,
        &[field("value", "BRAGNAN_CALENDAR_PRIVATE", Kind::List)],
    ),
    alone(
        "private_mcp",
        Group::Network,
        &[field("value", "BRAGNAN_MCP_PRIVATE", Kind::List)],
    ),
    alone(
        "private_apis",
        Group::Network,
        &[field("value", "BRAGNAN_API_PRIVATE", Kind::List)],
    ),
    alone(
        "private_vaults",
        Group::Network,
        &[field("value", "BRAGNAN_VAULT_IMPORT_PRIVATE", Kind::List)],
    ),
    alone(
        "private_ssh",
        Group::Network,
        &[field("value", "BRAGNAN_IMPORT_SSH_PRIVATE_HOSTS", Kind::List)],
    ),
    alone(
        "app_registries",
        Group::Network,
        &[field("value", "BRAGNAN_APP_REGISTRIES", Kind::List)],
    ),
    alone(
        "app_publishers",
        Group::Network,
        &[field("value", "BRAGNAN_APP_PUBLISHER_KEYS", Kind::List)],
    ),
    // The PeerTube servers whose player an answer may open (ADR-0180).
    alone(
        "video_sites",
        Group::Network,
        &[field("value", "BRAGNAN_VIDEO_SITES", Kind::List)],
    ),
    alone(
        "update_channel",
        Group::Network,
        &[field(
            "value",
            "BRAGNAN_UPDATE_CHANNEL",
            Kind::Choice(&["stable", "beta"]),
        )
        .or("stable")],
    ),
    // Which versions install themselves, and at what time (ADR-0121).
    alone(
        "auto_updates",
        Group::Network,
        &[
            field("value", "BRAGNAN_AUTO_UPDATES", Kind::Choice(AutoMode::NAMES)).or("patch"),
            field("hour", "BRAGNAN_AUTO_UPDATE_HOUR", number(0, 23)).or("3"),
        ],
    ),
    // Whether this installation is counted (ADR-0125). No default: nothing is sent until someone answers.
    Unit {
        id: "install_count",
        group: Group::Network,
        sensitive: false,
        anchor: None,
        fields: &[field(
            "value",
            "BRAGNAN_INSTALL_COUNT",
            Kind::Choice(&["on", "off"]),
        )],
    },
    // No defaults: until an administrator chooses, the installer's own limits apply.
    alone(
        "backups",
        Group::Limits,
        &[
            field("count", "BRAGNAN_BACKUP_KEEP", number(1, 365)),
            field("days", "BRAGNAN_BACKUP_KEEP_DAYS", number_or_none(1, 3650)),
            field("gb", "BRAGNAN_BACKUP_KEEP_GB", number_or_none(1, 100_000)),
        ],
    ),
    // The limits of the code sandbox (`bragnan_core::sandbox_limits`, ADR-0133). No defaults: what is left
    // empty follows the server, and the controller says what it is worth.
    alone(
        "sandbox_programs",
        Group::Limits,
        &[
            field("runs", "BRAGNAN_SANDBOX_MAX_RUNS", number(1, 64)),
            field("run_memory_mb", "BRAGNAN_SANDBOX_MEMORY_MB", number(64, 16_384)),
            field("run_cpus", "BRAGNAN_SANDBOX_CPUS", tenths(1, 160)),
            field("run_pids", "BRAGNAN_SANDBOX_PIDS", number(16, 4096)),
            field("run_work_mb", "BRAGNAN_SANDBOX_WORK_MB", number(16, 4096)),
            field(
                "browser_memory_mb",
                "BRAGNAN_SANDBOX_BROWSER_MEMORY_MB",
                number(512, 16_384),
            ),
        ],
    ),
    // Which of Bragnan's own browsers (ADR-0153): their images stay the server's.
    alone(
        "browser_engine",
        Group::Limits,
        &[field(
            "engine",
            "BRAGNAN_SANDBOX_BROWSER_ENGINE",
            Kind::Choice(bragnan_core::browser_engines::CHOICES),
        )
        .or(bragnan_core::browser_engines::AUTO)],
    ),
    // The one of the helpers of a request (ADR-0161).
    alone(
        "helpers_browser",
        Group::Limits,
        &[field(
            "engine",
            "BRAGNAN_SANDBOX_HELPERS_BROWSER",
            Kind::Choice(bragnan_core::browser_engines::FOR_HELPERS),
        )
        .or(bragnan_core::browser_engines::HELPERS)],
    ),
    // Where somebody's own one is (ADR-0154). Often with a key in it: it is sealed whole.
    alone(
        "own_browser",
        Group::Limits,
        &[secret(
            "address",
            "BRAGNAN_SANDBOX_OWN_BROWSER",
            "BRAGNAN_SANDBOX_OWN_BROWSER_FILE",
        )
        .required()],
    ),
    // The other machines that run programs and browsers (ADR-0209), each by its code, which starts programs there.
    alone(
        "sandbox_machines",
        Group::Network,
        &[secret(
            "codes",
            "BRAGNAN_SANDBOX_MACHINES",
            "BRAGNAN_SANDBOX_MACHINES_FILE",
        )
        .required()],
    ),
    // Whether it hides that a program drives it (ADR-0155): the terms of some sites are at stake, so that is
    // answered on its screen, where they are told.
    alone(
        "browser_camouflage",
        Group::Limits,
        &[field("enabled", "BRAGNAN_SANDBOX_BROWSER_CAMOUFLAGE", Kind::Toggle).or("false")],
    ),
    alone(
        "sandbox_workshops",
        Group::Limits,
        &[
            field("workshops", "BRAGNAN_SANDBOX_WORKSHOP_MAX", number(1, 64)),
            field(
                "workshop_memory_mb",
                "BRAGNAN_SANDBOX_WORKSHOP_MEMORY_MB",
                number(512, 65_536),
            ),
            field("workshop_cpus", "BRAGNAN_SANDBOX_WORKSHOP_CPUS", tenths(5, 640)),
            field(
                "workshop_disk_mb",
                "BRAGNAN_SANDBOX_WORKSHOP_DISK_MB",
                number(256, 1_048_576),
            ),
            field(
                "workshop_keep_free_mb",
                "BRAGNAN_SANDBOX_WORKSHOP_KEEP_FREE_MB",
                number(512, 1_048_576),
            ),
        ],
    ),
    alone(
        "sandbox_builds",
        Group::Limits,
        &[
            field(
                "build_memory_mb",
                "BRAGNAN_SANDBOX_BUILD_MEMORY_MB",
                number(768, 16_384),
            ),
            field("build_cpus", "BRAGNAN_SANDBOX_BUILD_CPUS", tenths(5, 160)),
            field(
                "build_work_mb",
                "BRAGNAN_SANDBOX_BUILD_WORK_MB",
                number(512, 8192),
            ),
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_and_variables_are_unique_and_anchors_exist() {
        let mut ids = HashSet::new();
        let mut variables = HashSet::new();
        for u in UNITS {
            assert!(ids.insert(u.id), "{} twice", u.id);
            for f in u.fields {
                assert!(variables.insert(f.variable), "{} twice", f.variable);
                // A secret is always read from a file; a long text (the certificates of a directory) may be.
                assert!(
                    f.kind == Kind::Long || (f.kind == Kind::Secret) == f.file.is_some(),
                    "{}",
                    f.variable
                );
                if let (Kind::Choice(of), Some(d)) = (f.kind, f.default) {
                    assert!(of.contains(&d), "{}", f.variable);
                }
            }
            if let Some(a) = u.anchor {
                assert!(u.field(a).is_some_and(|f| f.required), "{}", u.id);
            }
        }
    }

    /// A new limit says what people see when it is reached, or why nothing waits for it (ADR-0142).
    #[test]
    fn every_limit_is_explained_when_it_is_reached() {
        use bragnan_core::blocks;
        let mut raised = HashSet::new();
        for kind in blocks::Kind::ALL {
            let Some(r) = &kind.ways().raise else { continue };
            let u = unit(&r.setting).unwrap_or_else(|| panic!("no setting is called {}", r.setting));
            assert!(u.field(&r.field).is_some(), "{}.{}", r.setting, r.field);
            raised.insert(u.id);
        }
        for u in UNITS.iter().filter(|u| u.group == Group::Limits) {
            assert!(
                raised.contains(u.id) != blocks::silent(u.id).is_some(),
                "contracts/blocks.json: `{}` belongs in the `raise` of a kind, or in `silent` with the reason",
                u.id
            );
        }
    }

    /// The list people read and the settings are the same features, in the same order, with the same start.
    #[test]
    fn every_feature_with_a_switch_of_its_own_is_a_setting() {
        let switches: Vec<_> = UNITS
            .iter()
            .filter(|u| u.id.starts_with(features::SETTING))
            .collect();
        let own: Vec<_> = features::own().collect();
        assert_eq!(switches.len(), own.len());
        for (u, f) in switches.iter().zip(own) {
            assert_eq!(Some(u.id), f.setting().as_deref());
            assert_eq!(u.group, Group::Features, "{}", u.id);
            let [field] = u.fields else {
                panic!("{}: one field", u.id)
            };
            let variable = format!("{}{}", features::VARIABLE, f.id.to_ascii_uppercase());
            assert_eq!(field.variable, variable);
            assert_eq!(
                field.default,
                Some(if f.default { "on" } else { "off" }),
                "{}",
                u.id
            );
        }
        for f in features::all()
            .iter()
            .filter(|f| f.switch == features::Switch::Setting)
        {
            assert!(unit(&f.id).is_some(), "no setting is called {}", f.id);
        }
    }

    #[test]
    fn every_limit_of_the_sandbox_is_a_setting_that_accepts_the_same() {
        for l in bragnan_core::sandbox_limits::LIMITS {
            let (_, f) = of_variable(l.variable).expect("every limit has its setting");
            assert_eq!(f.name, l.key);
            assert_eq!(f.default, None, "{}: it follows the server", l.key);
            let (min, max) = match f.kind {
                Kind::Number {
                    min,
                    max,
                    zero: false,
                } if l.whole => (min as f64, max as f64),
                Kind::Decimal { min, max } if !l.whole => (min as f64 / 10.0, max as f64 / 10.0),
                other => panic!("{}: {other:?}", l.key),
            };
            assert_eq!((min, max), (l.min, l.max), "{}", l.key);
        }
    }

    #[test]
    fn what_asks_for_the_password_or_a_key_is_never_changed_from_the_chat() {
        for u in UNITS.iter().filter(|u| u.from_chat()) {
            assert!(!u.sensitive, "{}", u.id);
            assert!(u.fields.iter().all(|f| f.kind != Kind::Secret), "{}", u.id);
        }
        let chat = |id: &str| unit(id).is_some_and(Unit::from_chat);
        assert!(chat("max_upload") && chat("request_limits") && chat("learning"));
        assert!(!chat("browser_camouflage"));
        assert!(!chat("trusted_proxies") && !chat("app_publishers") && !chat("oidc") && !chat("web_search"));
    }

    /// Every setting with what accepting a proposal does: a new one opens its screen until somebody writes
    /// here why it may do more, or less.
    #[test]
    fn what_accepting_a_proposal_does_was_decided_for_each_setting() {
        let of = |accept: Accept| -> Vec<&str> {
            UNITS
                .iter()
                .filter(|u| u.accept() == accept)
                .map(|u| u.id)
                .collect()
        };
        for u in UNITS {
            let secret = u.fields.iter().any(|f| f.kind == Kind::Secret);
            match u.accept() {
                // Applied by a click: nothing its screen asks the password for, and no key it cannot do without.
                Accept::Apply => {
                    assert!(!u.sensitive, "{}", u.id);
                    assert!(
                        !u.fields.iter().any(|f| f.kind == Kind::Secret && f.required),
                        "{}",
                        u.id
                    );
                }
                Accept::Password => assert!(u.sensitive && !secret, "{}", u.id),
                // Its screen asks for the password by itself when it must.
                // Without a key: Signal, whose phone is linked there with a code to scan; Gotify, whose
                // address is where people's notifications go; the service of places, which is told what people
                // look for; what writes down speech, which decides who hears everyone; whether this
                // installation is counted, and whether the browser hides that a program drives it, which are answered where they
                // are explained. A feature that opens a way in, or lets something out, is read about first.
                Accept::Screen => assert!(
                    secret
                        || u.feature().is_some_and(|f| f.sensitive)
                        || [
                            "signal",
                            "gotify",
                            "places",
                            "dictation",
                            "install_count",
                            "browser_camouflage"
                        ]
                        .contains(&u.id),
                    "{} could be applied: say so in accept()",
                    u.id
                ),
                Accept::Never => assert!(u.sensitive, "{}", u.id),
            }
        }
        assert_eq!(
            of(Accept::Never),
            [
                "robot_check",
                "oidc",
                "saml",
                "ldap",
                "webhooks",
                "trusted_proxies",
                "app_registries",
                "app_publishers",
                "video_sites",
                "sandbox_machines"
            ]
        );
    }

    #[test]
    fn a_unit_with_secrets_says_whom_they_are_for_unless_the_secret_says_it() {
        for u in UNITS {
            let secrets = u.fields.iter().filter(|f| f.kind == Kind::Secret).count();
            // A Telegram, Discord, Viber or Zalo token names its bot, Slack's tokens their app, LINE's
            // their channel, a Google service account key its account, Expo's only goes to Expo,
            // a key of a scientific source only to that source, Together's only to Together, one's own
            // browser is an address, and the code of a machine has its address in it.
            let named = [
                "telegram",
                "discord",
                "slack",
                "viber",
                "zalo",
                "pushover",
                "line",
                "google_chat",
                "mobile_push",
                "papers",
                "together",
                "own_browser",
                "sandbox_machines",
            ];
            if secrets > 0 && !named.contains(&u.id) {
                assert!(u.anchor.is_some(), "{}", u.id);
            }
        }
    }
}
