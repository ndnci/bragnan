//! Agent core (ADR-0005).
//!
//! - [`protocol`]: typed run/step statuses and event types shared with clients.
//! - [`events`]: append-only, gapless per-run event log (persist first, then notify).
//! - [`runs`]: run lifecycle — creation from a user message, cancellation, state transitions.
//! - [`hub`]: process-local fan-out of PostgreSQL notifications to live subscribers (SSE).

pub mod events;
pub mod executor;
pub mod hub;
pub mod protocol;
pub mod providers;
pub mod runs;
pub mod steps;

/// Queue and job kind used to execute runs.
pub const RUN_QUEUE: &str = "agent";
pub const RUN_JOB_KIND: &str = "agent.run";
