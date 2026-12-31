//! Identity: bootstrap of the first administrator, password authentication, sessions, profiles
//! and workspaces. Authentication lookups are explicit system paths (they run before an identity
//! exists); everything else runs inside RLS-scoped transactions.

pub mod accounts;
pub mod api_tokens;
pub mod auth;
pub mod avatar;
pub mod bootstrap;
pub mod directory;
pub mod home_layouts;
pub mod invitations;
pub mod ldap;
pub mod mfa;
pub mod name;
pub mod oidc;
pub mod pairing;
pub mod passkeys;
pub mod password;
pub mod preferences;
pub mod profile;
pub mod public_address;
pub mod roles;
pub mod saml;
pub mod scim;
pub mod session;
pub mod validate;
pub mod workspace;

pub use name::PersonName;
pub use session::{AuthContext, IssuedSession, SessionKind, SessionMeta};
