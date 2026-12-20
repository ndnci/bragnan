//! Models that run on this server (ADR-0087): what can be installed, whether the machine can run
//! it, and the client of LocalAI, the optional service that downloads and runs them.
//!
//! Nothing here runs a model or keeps a file: LocalAI does. This crate knows its API, closed to
//! what Bragnan needs, and never passes on what it answers without reading it first.

pub mod catalog;
pub mod client;
pub mod machine;
pub mod settings;

pub use catalog::{CatalogModel, catalog, model};
pub use client::{LocalAi, LocalAiError, Progress};
pub use machine::{Assessment, Machine, Rating, Reason};
pub use settings::{ModelSettings, ServiceSettings};
