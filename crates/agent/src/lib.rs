//! Agent core (ADR-0005).
//!
//! - [`protocol`]: typed run/step statuses and event types shared with clients.
//! - [`events`]: append-only, gapless per-run event log (persist first, then notify).
//! - [`runs`]: run lifecycle — creation from a user message, cancellation, state transitions.
//! - [`hub`]: process-local fan-out of PostgreSQL notifications to live subscribers (SSE).
//! - [`executor`]: the tool-calling agent loop, with checkpoints ([`turns`]) and stop rules.
//! - [`tools`]: tool definitions, validation and the registry; [`policy`] and [`approvals`] decide
//!   whether a call may run (ADR-0009).
//! - [`toolset`] and [`tiering`]: which tools and which model a request gets (ADR-0012).

// First: every module says its steps with `said!`.
#[macro_use]
pub mod said;

pub mod about;
pub mod about_automation;
pub mod accept_all;
pub mod activity;
pub mod advice;
pub mod alone;
pub mod answer_apps;
pub mod answer_links;
pub mod answer_pictures;
pub mod app_build;
pub mod app_review;
pub mod approvals;
pub mod arbiter;
pub mod arranging;
mod aside;
pub mod asks;
pub mod attachments;
pub mod automation_care;
pub mod autonomy;
pub mod board;
pub mod browser_recording;
pub mod browser_sessions;
pub mod browser_sites;
pub mod budgets;
pub mod calls;
pub mod card_limits;
pub mod chat;
pub mod chat_commands;
pub mod chat_files;
pub mod compare;
pub mod computers;
pub mod copying;
pub mod embedding_models;
pub mod erase;
pub mod events;
pub mod executor;
pub mod feature_requests;
pub mod first_install;
pub mod given;
pub mod goals;
pub mod grants;
pub mod group_space;
pub mod guidance;
pub mod habits;
pub mod health_data;
pub mod helpers;
pub mod home;
pub mod hub;
pub mod imports;
pub mod interpreting;
pub mod introduction;
pub mod kept_folders;
pub mod kits;
pub mod learning;
pub mod left_work;
pub mod limits;
pub mod link_previews;
pub mod live;
pub mod local_models;
pub mod long_past;
pub mod lookup;
pub mod mcp_server;
pub mod media_jobs;
pub mod media_routes;
pub mod meetings;
pub mod memory;
pub mod memory_night;
pub mod memory_tidy;
pub mod missing;
pub mod model_choice;
pub mod model_ends;
pub mod moving;
pub mod news;
pub mod own_checks;
pub mod packs;
pub mod page_values;
pub mod policy;
pub mod private;
pub mod program_uses;
pub mod proposals;
pub mod protocol;
pub mod providers;
pub mod public_apps;
pub mod purchases;
pub mod query_vectors;
pub mod recordings;
pub mod release_notes;
pub mod reliability;
pub mod requests;
pub mod robots;
pub mod routing;
pub mod runs;
pub mod sandbox_features;
pub mod scans;
pub mod script_grants;
pub mod second_opinion;
pub mod security_check;
pub mod self_check;
pub mod service_events;
pub mod settings_catalog;
pub mod shipped_skills;
pub mod sight;
pub mod sights;
pub mod sign_ins;
pub mod skill_catalog;
pub mod skill_files;
pub mod skills;
pub mod sources;
pub mod stats;
pub mod steps;
pub mod talks;
pub mod teaching;
pub mod tested_code;
pub mod threads;
pub mod tiering;
pub mod together;
pub mod tools;
pub mod toolset;
pub mod topic_titles;
pub mod training;
pub mod traps;
pub mod turns;
pub mod urgent;
pub mod usage;
pub mod usual;
pub mod versions;
pub mod voice;
pub mod voice_local;
pub mod wake;
pub mod ways;
pub mod who;
pub mod workshops;

/// Queue and job kind used to execute runs.
pub const RUN_QUEUE: &str = "agent";
/// Requests and what the agent does aside, at the same time: they mostly wait for models and sites.
pub const RUN_PLACES: usize = 12;
/// How many of them one person takes at most: their long researches never hold up the others.
pub const RUN_PLACES_PER_PERSON: i64 = 4;
pub const RUN_JOB_KIND: &str = "agent.run";
