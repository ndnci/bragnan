//! Apps (§14): installable extensions that add tools, an interface and their own data, run in a
//! WebAssembly sandbox with only the capabilities their manifest declares and the user accepted.
//! See ADR-0018.

pub mod answer_picture;
pub mod catalog;
pub mod drafts;
#[cfg(feature = "fake-registry")]
pub mod fake_registry;
pub mod from_answer;
pub mod limits;
pub mod manifest;
pub mod market;
pub mod package;
pub mod page;
pub mod publish;
pub mod python;
pub mod registry;
pub mod remote;
pub mod review;
pub mod runtime;
pub mod sources;
pub mod store;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("invalid manifest: {0}")]
    Manifest(String),
    #[error("incompatible app: {0}")]
    Incompatible(String),
    #[error("invalid package: {0}")]
    Package(String),
    #[error("the package signature does not match its content")]
    Signature,
    #[error("invalid module: {0}")]
    Module(String),
    #[error("app runtime: {0}")]
    Runtime(String),
}
