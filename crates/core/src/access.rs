//! What a person may do on the instance (ADR-0096). A role is a set of these capabilities and its
//! limits; the database holds the same closed list (`roles.capabilities`, `app_can`).

use crate::error::{Error, ErrorKind, FieldError};

macro_rules! capabilities {
    ($($(#[$doc:meta])* $name:ident = $id:literal, $admin:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Capability { $($(#[$doc])* $name,)* }

        impl Capability {
            pub const ALL: &[Capability] = &[$(Capability::$name,)*];

            /// Its name in the database and the API.
            pub const fn as_str(self) -> &'static str {
                match self { $(Capability::$name => $id,)* }
            }

            pub fn parse(s: &str) -> Option<Self> {
                match s { $($id => Some(Capability::$name),)* _ => None }
            }

            /// To run the instance, rather than to use it.
            pub const fn administration(self) -> bool {
                match self { $(Capability::$name => $admin,)* }
            }
        }
    };
}

capabilities! {
    /// Make owners and change them. Only the provided owner role has it.
    Owners = "owners", true;
    /// Accounts, invitations, and giving a role.
    People = "people", true;
    /// Write, change and delete roles.
    Roles = "roles", true;
    /// Read the audit log.
    Audit = "audit", true;
    /// Shared models, the models of this server, voices, memory search, how models are chosen.
    Models = "models", true;
    /// Spending limits for anyone, and what everyone used.
    Limits = "limits", true;
    /// What the code sandbox allows, and the stop switch of every agent.
    Features = "features", true;
    /// The apps everyone can install, app catalogs and registry reviews.
    Apps = "apps", true;
    /// Services people sign in to, chat apps, the GitHub app, outgoing mail, domains, addresses.
    Connections = "connections", true;
    /// Storage, retention, network, single sign-on, updates, backups and the health of the server.
    Server = "server", true;
    /// Give work to the assistant.
    Ask = "ask", false;
    /// Add and change what they keep: files, tasks, memory, spaces.
    Write = "write", false;
    /// Find every account when inviting into a shared space, without seeing its address (ADR-0302).
    /// It makes nobody an administrator: their assistant is not freer, and they open no screen of Administration.
    FindPeople = "find_people", false;
    /// Work that runs by itself.
    Automations = "automations", false;
    /// Long requests, with the larger limits of deep research (ADR-0098).
    DeepResearch = "deep_research", false;
    /// Run code in the sandbox.
    Code = "code", false;
    /// Run code that reaches the internet.
    CodeOnline = "code_online", false;
    /// A workshop: an environment of their own that keeps its software.
    Workshop = "workshop", false;
    /// A browser the assistant drives.
    Browser = "browser", false;
    /// Create images, videos and sound.
    Media = "media", false;
    /// Connect their mail, calendars, drives, chat apps, APIs and MCP servers.
    Connect = "connect", false;
    /// Add model providers of their own.
    OwnModels = "own_models", false;
    /// Send apps and skills to the catalog.
    Publish = "publish", false;
    /// API tokens.
    Api = "api", false;
    /// Links that open a file without an account.
    ShareLinks = "share_links", false;
    /// Create virtual payment cards.
    Cards = "cards", false;
    /// Let the assistant buy.
    Payments = "payments", false;
}

impl Capability {
    /// The refusal of someone whose role does not have it; clients read which one is missing.
    pub fn refusal(self) -> Error {
        let mut e = Error::new(
            ErrorKind::Forbidden,
            format!("Your role does not allow this ({}).", self.as_str()),
        );
        e.fields = vec![FieldError {
            field: "role".into(),
            code: self.as_str().into(),
        }];
        e
    }
}

/// A set of capabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities(u32);

impl Capabilities {
    pub fn has(self, c: Capability) -> bool {
        self.0 & (1 << c as u32) != 0
    }

    pub fn with(self, c: Capability) -> Self {
        Self(self.0 | 1 << c as u32)
    }

    pub fn iter(self) -> impl Iterator<Item = Capability> {
        Capability::ALL.iter().copied().filter(move |c| self.has(*c))
    }

    /// Only what serves to use Bragnan: what an API token has.
    pub fn without_administration(self) -> Self {
        self.iter().filter(|c| !c.administration()).collect()
    }

    /// Any capability to run the instance.
    pub fn any_administration(self) -> bool {
        self.iter().any(Capability::administration)
    }

    /// Reads what the database holds; a name this version does not know gives nothing.
    pub fn read(names: &[String]) -> Self {
        names.iter().filter_map(|n| Capability::parse(n)).collect()
    }

    pub fn require(self, c: Capability) -> Result<(), Error> {
        if self.has(c) { Ok(()) } else { Err(c.refusal()) }
    }
}

impl FromIterator<Capability> for Capabilities {
    fn from_iter<T: IntoIterator<Item = Capability>>(iter: T) -> Self {
        iter.into_iter().fold(Self::default(), Self::with)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn names_go_back_and_forth() {
        for c in Capability::ALL {
            assert_eq!(Capability::parse(c.as_str()), Some(*c));
        }
        assert!(Capability::ALL.len() <= 32);
        assert_eq!(Capability::parse("root"), None);
    }

    #[test]
    fn a_set_holds_only_what_was_put_in() {
        let set = Capabilities::read(&["ask".into(), "server".into(), "unknown".into()]);
        assert!(set.has(Capability::Ask) && set.has(Capability::Server) && !set.has(Capability::People));
        assert_eq!(set.iter().count(), 2);
        assert!(set.any_administration());
        let token = set.without_administration();
        assert!(token.has(Capability::Ask) && !token.any_administration());
        let refused = token.require(Capability::Server).unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Forbidden);
        assert_eq!(refused.fields[0].code, "server");
    }
}
