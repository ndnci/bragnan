//! Shared foundations used by every Bragnan crate.

pub mod accents;
pub mod access;
pub mod app_links;
pub mod backgrounds;
pub mod blocks;
pub mod browser_engines;
pub mod config;
pub mod error;
pub mod features;
pub mod hidden;
pub mod host;
pub mod hostname;
pub mod ids;
pub mod install_proof;
pub mod isolation;
pub mod layouts;
pub mod locale;
pub mod own_container;
pub mod personal;
pub mod platform;
pub mod players;
pub mod proxies;
pub mod redact;
pub mod reference;
pub mod sandbox_limits;
pub mod sandbox_machines;
pub mod telemetry;
pub mod token;
pub mod turns;

pub use error::{Error, ErrorKind, Result};
