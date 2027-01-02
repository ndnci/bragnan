//! Bragnan HTTP API.

pub mod access;
pub mod auth;
pub mod error;
pub mod health_center;
pub mod hosting;
pub mod live;
pub mod metrics;
pub mod openapi;
pub mod other_domain;
pub mod ratelimit;
pub mod rates;
pub mod robot_check;
pub mod routes;
pub mod sign_in_guard;
pub mod state;
pub mod weather;

use std::time::Duration;

use axum::{
    Router,
    extract::{Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use http::{HeaderName, HeaderValue, header};
use tower::ServiceBuilder;
use tower_http::{
    limit::RequestBodyLimitLayer,
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    sensitive_headers::SetSensitiveRequestHeadersLayer,
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

pub use state::AppState;

/// Largest document upload or memory import (the extractor's own limit, plus some room).
const LARGE_BODY_BYTES: usize = 26 * 1024 * 1024;

const REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

/// Builds the full application router with middleware.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/setup/status", get(routes::setup::status))
        .route("/setup/bootstrap", post(routes::setup::bootstrap))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/login/second-factor", post(routes::auth::second_factor))
        .route("/auth/robot-check", get(routes::sign_in_protection::robot_check))
        .route(
            "/admin/sign-in-protection",
            get(routes::sign_in_protection::get_protection),
        )
        .route(
            "/admin/sign-in-protection/held/{id}",
            delete(routes::sign_in_protection::let_in),
        )
        .route(
            "/admin/sign-in-protection/try",
            post(routes::sign_in_protection::try_check),
        )
        .route("/auth/refresh", post(routes::auth::refresh))
        .route("/auth/pair", post(routes::pairing::redeem))
        .route("/auth/passkey/options", post(routes::passkeys::login_options))
        .route("/auth/passkey", post(routes::passkeys::login))
        .route(
            "/me/passkeys",
            get(routes::passkeys::list).post(routes::passkeys::add),
        )
        .route(
            "/me/passkeys/options",
            post(routes::passkeys::registration_options),
        )
        .route("/me/passkeys/{id}", delete(routes::passkeys::remove))
        .route(
            "/me/tokens",
            get(routes::api_tokens::list).post(routes::api_tokens::create),
        )
        .route("/me/tokens/{id}", delete(routes::api_tokens::revoke))
        .route("/stats", get(routes::stats::get_stats))
        .route("/stats/export", get(routes::stats::export_stats))
        .route("/health", get(routes::health_center::report))
        .route("/admin/diagnostics", get(routes::health_center::diagnostics))
        .route("/admin/health/recheck", post(routes::health_center::recheck))
        .route("/admin/health/checks/{id}", put(routes::health_center::accept))
        .route(
            "/health/own-access/close",
            post(routes::health_center::close_idle_access),
        )
        .route(
            "/admin/vault/rotate",
            post(routes::health_center::rotate_vault_keys),
        )
        .route("/apps", get(routes::apps::list))
        .route("/apps/store", get(routes::app_store::list))
        .route("/apps/store/media", get(routes::app_store::media))
        .route("/apps/store/{app_id}", get(routes::app_store::page))
        .route("/apps/store/{app_id}/install", post(routes::app_store::install))
        .route("/apps/store/{app_id}/update", post(routes::app_store::update))
        .route("/apps/store/{app_id}/request", post(routes::app_store::request))
        .route("/apps/publications", get(routes::app_store::publications))
        .route("/apps/drafts/{id}/publish", post(routes::app_store::publish))
        .route(
            "/admin/apps/policy",
            get(routes::app_store::get_policy).put(routes::app_store::set_policy),
        )
        .route(
            "/admin/apps/store/{app_id}/decline",
            post(routes::app_store::decline),
        )
        .route("/apps/drafts", get(routes::app_drafts::list))
        .route(
            "/apps/drafts/{id}",
            get(routes::app_drafts::detail).delete(routes::app_drafts::remove),
        )
        .route("/apps/drafts/{id}/install", post(routes::app_drafts::install))
        .route("/apps/drafts/{id}/review", post(routes::app_drafts::review))
        .route("/apps/drafts/{id}/submit", post(routes::app_drafts::submit))
        .route("/apps/drafts/{id}/package", get(routes::app_drafts::download))
        .route(
            "/apps/drafts/{id}/screenshots/{name}",
            get(routes::app_drafts::screenshot),
        )
        .route("/apps/install", post(routes::apps::install))
        .route(
            "/apps/{app_id}",
            axum::routing::patch(routes::apps::update_flags).delete(routes::apps::uninstall),
        )
        .route("/apps/{app_id}/version", post(routes::apps::switch_version))
        .route("/apps/{app_id}/rollback", post(routes::apps::rollback))
        .route("/apps/{app_id}/call", post(routes::apps::call))
        .route("/apps/{app_id}/page", get(routes::app_page::get))
        .route(
            "/apps/{app_id}/public",
            put(routes::public_apps::put).delete(routes::public_apps::remove),
        )
        .route("/me/public-apps", get(routes::public_apps::list))
        .route("/shared/app", post(routes::public_apps::open))
        .route("/apps/{app_id}/connections/{name}", put(routes::app_page::choose))
        .route(
            "/apps/{app_id}/live",
            post(routes::live::read_app).put(routes::live::settle_app),
        )
        .route("/apps/{app_id}/press", post(routes::live::press_app))
        .route("/skills", get(routes::skills::list).post(routes::skills::create))
        .route("/skills/import", post(routes::skills::import))
        .route("/skills/learning", get(routes::skills::learning_mode))
        .route("/skills/changes/{id}", post(routes::skills::decide_change))
        .route("/skills/{id}/versions", get(routes::skills::versions))
        .route(
            "/skills/{id}/versions/{version}/restore",
            post(routes::skills::restore_version),
        )
        .route("/skills/catalog", get(routes::skill_catalog::list))
        .route("/skills/catalog/{id}", get(routes::skill_catalog::page))
        .route(
            "/skills/catalog/{id}/install",
            post(routes::skill_catalog::install),
        )
        .route("/skills/publications", get(routes::skill_catalog::publications))
        .route("/skills/shipped", get(routes::skill_catalog::missing))
        .route(
            "/skills/shipped/{name}/restore",
            post(routes::skill_catalog::restore),
        )
        .route("/skills/{id}/publish", post(routes::skill_catalog::publish))
        .route("/skills/{id}/files", get(routes::skills::files))
        .route(
            "/skills/{id}",
            axum::routing::put(routes::skills::update).delete(routes::skills::delete),
        )
        .route(
            "/skills/{id}/status",
            axum::routing::put(routes::skills::set_status),
        )
        .route("/skills/{id}/export", get(routes::skills::export))
        .route(
            "/mail/accounts",
            get(routes::mail::list).post(routes::mail::create),
        )
        .route(
            "/mail/accounts/{id}",
            axum::routing::patch(routes::mail::update).delete(routes::mail::delete),
        )
        .route("/mail/unread", get(routes::mail::unread))
        .route("/mail/accounts/oauth", post(routes::mail::start_oauth))
        .route("/mail/accounts/{id}/test", post(routes::mail::test))
        .route("/mail/accounts/{id}/commands", get(routes::mail::commands))
        .route(
            "/calendar/accounts",
            get(routes::calendar::list).post(routes::calendar::create),
        )
        .route("/calendar/accounts/oauth", post(routes::calendar::start_oauth))
        .route(
            "/calendar/accounts/{id}",
            axum::routing::patch(routes::calendar::update).delete(routes::calendar::delete),
        )
        .route("/calendar/accounts/{id}/sync", post(routes::calendar::sync_now))
        .route("/contacts", get(routes::contacts::search))
        .route(
            "/contacts/accounts",
            get(routes::contacts::accounts).post(routes::contacts::create),
        )
        .route("/contacts/accounts/oauth", post(routes::contacts::start_oauth))
        .route(
            "/contacts/accounts/{id}",
            axum::routing::patch(routes::contacts::update).delete(routes::contacts::delete),
        )
        .route("/contacts/accounts/{id}/sync", post(routes::contacts::sync_now))
        .route(
            "/health-data",
            get(routes::health_data::overview).delete(routes::health_data::remove),
        )
        .route(
            "/health-data/days",
            get(routes::health_data::days).put(routes::health_data::send),
        )
        .route("/bank", get(routes::bank::overview))
        .route("/bank/lines", get(routes::bank::lines))
        .route("/bank/simplefin", post(routes::bank::connect_simplefin))
        .route(
            "/bank/key",
            axum::routing::put(routes::bank::save_key).delete(routes::bank::forget_key),
        )
        .route("/bank/banks", get(routes::bank::banks))
        .route("/bank/connect", post(routes::bank::connect))
        .route("/bank/back", get(routes::bank::back))
        .route(
            "/bank/sources/{id}",
            axum::routing::patch(routes::bank::update).delete(routes::bank::remove),
        )
        .route("/bank/sources/{id}/sync", post(routes::bank::sync_now))
        .route(
            "/calendar/calendars/{id}",
            axum::routing::patch(routes::calendar::update_calendar),
        )
        .route(
            "/calendar/events",
            get(routes::calendar::events).post(routes::calendar::create_event),
        )
        .route(
            "/calendar/events/{id}",
            get(routes::calendar::get_event)
                .patch(routes::calendar::update_event)
                .delete(routes::calendar::delete_event),
        )
        .route("/chats", get(routes::chats::list))
        .route("/chats/channels", get(routes::chats::channels))
        .route("/chats/codes", post(routes::chats::create_code))
        .route("/chats/destinations", post(routes::chats::create_destination))
        .route(
            "/chats/groups/{id}",
            axum::routing::patch(routes::chats::update_group).delete(routes::chats::delete_group),
        )
        .route(
            "/chats/places/{id}",
            axum::routing::patch(routes::chats::update_place),
        )
        .route(
            "/chats/{id}",
            axum::routing::patch(routes::chats::update).delete(routes::chats::delete),
        )
        .route(
            "/channels/{channel}/webhook",
            get(routes::chats::verify).post(routes::chats::webhook),
        )
        .route("/oauth/providers", get(routes::oauth::providers))
        .route("/oauth/connections", get(routes::oauth::list))
        .route(
            "/oauth/connections/{id}",
            axum::routing::delete(routes::oauth::delete),
        )
        .route("/oauth/connections/{id}/check", post(routes::oauth::check))
        .route("/oauth/callback", get(routes::oauth::callback))
        .route("/oauth/client.json", get(routes::oauth::client_document))
        // GitHub (ADR-0078).
        .route(
            "/admin/github",
            get(routes::github::admin_view).delete(routes::github::remove),
        )
        .route("/admin/github/manifest", get(routes::github::manifest_page))
        .route("/admin/github/test", post(routes::github::test))
        .route(
            "/github/manifest/callback",
            get(routes::github::manifest_callback),
        )
        .route(
            "/github",
            get(routes::github::status).delete(routes::github::disconnect),
        )
        .route("/github/connect", post(routes::github::connect))
        .route("/github/callback", get(routes::github::callback))
        .route("/github/setup", get(routes::github::setup))
        .route("/github/refresh", post(routes::github::refresh))
        .route("/github/repositories", get(routes::github::repositories))
        .route("/github/branches", get(routes::github::branches))
        .route(
            "/apps/drafts/{id}/github",
            get(routes::github::draft)
                .put(routes::github::link_draft)
                .delete(routes::github::unlink_draft),
        )
        .route("/apps/drafts/{id}/github/push", post(routes::github::push_draft))
        .route("/apis/services", get(routes::apis::ready_made))
        .route("/apis/{id}/decline", post(routes::apis::decline))
        .route("/apis/{id}/approve", post(routes::apis::approve))
        .route("/apis/{id}/check", post(routes::apis::check))
        .route("/apis/{id}/sign-in", post(routes::apis::sign_in))
        .route("/apis/{id}/operations", get(routes::apis::operations))
        .route("/mcp/servers", get(routes::mcp::list).post(routes::mcp::create))
        .route(
            "/mcp/servers/{id}",
            axum::routing::patch(routes::mcp::update).delete(routes::mcp::delete),
        )
        .route("/mcp/servers/sign-in", post(routes::mcp::sign_in))
        .route("/mcp/servers/{id}/sign-in", post(routes::mcp::sign_in_again))
        .route("/mcp/servers/{id}/check", post(routes::mcp::check))
        .route("/mcp/servers/{id}/accept", post(routes::mcp::accept))
        .route("/mcp/servers/{id}/events", get(routes::mcp::events))
        .route("/mcp/screens/{id}", get(routes::mcp_screens::get))
        .route("/mcp/screens/{id}/page", get(routes::mcp_screens::page))
        .route("/mcp/screens/{id}/call", post(routes::mcp_screens::call))
        .route("/mcp/servers/{id}/approve", post(routes::mcp::approve))
        .route(
            "/mcp",
            post(routes::mcp::endpoint)
                .get(routes::mcp::not_allowed)
                .delete(routes::mcp::not_allowed),
        )
        .route("/openai/models", get(routes::openai::models))
        .route("/openai/chat/completions", post(routes::openai::chat))
        .route(
            "/apps/{app_id}/secrets/{name}",
            axum::routing::put(routes::apps::set_secret).delete(routes::apps::clear_secret),
        )
        .route("/apps/{app_id}/data", get(routes::apps::export_data))
        .route("/apps/files/{checksum}/{*path}", get(routes::apps::file))
        .route("/registry", get(routes::registry::info))
        .route("/registry/index.json", get(routes::registry::index))
        .route("/registry/index.json.sig", get(routes::registry::index_signature))
        .route("/registry/packages/{file}", get(routes::registry::package))
        .route("/registry/submissions", get(routes::registry::list))
        .route("/registry/submissions/{id}", get(routes::registry::detail))
        .route(
            "/registry/submissions/{id}/files/{*path}",
            get(routes::registry::file),
        )
        .route(
            "/registry/submissions/{id}/withdraw",
            post(routes::registry::withdraw),
        )
        .route(
            "/registry/submissions/{id}/review",
            post(routes::registry::review),
        )
        .route(
            "/registry/submissions/{id}/unpublish",
            post(routes::registry::unpublish),
        )
        .route("/admin/apps/registries", get(routes::registry::sources_list))
        .route(
            "/admin/apps/registries/refresh",
            post(routes::registry::sources_refresh),
        )
        .route("/admin/apps/registries/add", post(routes::registry::sources_add))
        .route(
            "/admin/apps/packages/{checksum}",
            axum::routing::delete(routes::apps::remove_package),
        )
        .route("/admin/apps/blocks", post(routes::apps::block))
        .route(
            "/admin/apps/blocks/{id}",
            axum::routing::delete(routes::apps::unblock),
        )
        .route("/admin/updates", get(routes::updates::status))
        .route("/instance/state", get(routes::updates::instance_state))
        .route(
            "/admin/apps/python",
            get(routes::python_apps::status).put(routes::python_apps::set),
        )
        .route("/admin/updates/check", post(routes::updates::check_now))
        .route("/admin/updates/history", get(routes::updates::history))
        .route("/admin/updates/notes", post(routes::updates::notes))
        .route("/admin/updates/pictures/{sha256}", get(routes::updates::picture))
        .route(
            "/admin/updates/checks",
            axum::routing::put(routes::updates::set_checks),
        )
        .route("/admin/addresses", get(routes::addresses::admin_view))
        .route("/admin/addresses/domain", post(routes::addresses::set_up_domain))
        .route("/admin/addresses/check", post(routes::addresses::check_domain))
        .route(
            "/me/addresses",
            get(routes::addresses::mine).post(routes::addresses::create),
        )
        .route("/me/addresses/{id}", delete(routes::addresses::remove))
        .route(
            "/me/addresses/messages",
            get(routes::addresses::messages).post(routes::addresses::send),
        )
        .route("/me/addresses/messages/{id}", get(routes::addresses::message))
        .route(
            "/admin/domains",
            get(routes::domains::list).post(routes::domains::add),
        )
        .route("/admin/domains/{id}", delete(routes::domains::remove))
        .route("/admin/domains/{id}/check", post(routes::domains::check))
        .route("/admin/domains/{id}/mail", post(routes::domains::use_for_mail))
        .route("/admin/domains/{id}/pages", put(routes::domains::for_pages))
        .route("/admin/domains/{id}/main", post(routes::domains::make_main))
        .route("/admin/domains/{id}/settled", post(routes::domains::settle))
        .route(
            "/admin/domains/{id}/platform",
            post(routes::domains::serve_on_platform),
        )
        .route("/domains/allowed", get(routes::domains::allowed))
        .route("/players", get(routes::players::list))
        .route("/admin/subscription", get(routes::hosting::get))
        .route("/admin/server", get(routes::server::get_server))
        .route("/admin/server/use", get(routes::work::get_use))
        .route(
            "/admin/server/disk",
            get(routes::disk::get_disk).post(routes::disk::read_disk),
        )
        .route(
            "/admin/install-count",
            get(routes::install_count::get_install_count),
        )
        .route("/admin/work", get(routes::work::list_work))
        .route("/admin/work/{source}/{id}/stop", post(routes::work::stop_work))
        .route("/admin/server/jobs", post(routes::server::start_job))
        .route(
            "/admin/terminal",
            get(routes::terminal::about).post(routes::terminal::open),
        )
        .route("/admin/terminal/{id}", delete(routes::terminal::close))
        .route("/admin/terminal/{id}/shown", get(routes::terminal::shown))
        .route("/admin/terminal/{id}/typed", post(routes::terminal::typed))
        .route("/admin/terminal/{id}/size", post(routes::terminal::resize))
        .route("/admin/server/jobs/log", get(routes::server::job_log))
        .route(
            "/admin/server/backups",
            axum::routing::put(routes::server::set_backups),
        )
        .route(
            "/admin/server/antivirus",
            axum::routing::put(routes::server::set_antivirus),
        )
        .route(
            "/admin/platform",
            get(routes::platform::get_platform)
                .put(routes::platform::connect)
                .delete(routes::platform::disconnect),
        )
        .route("/admin/platform/test", post(routes::platform::test))
        .route("/admin/platform/update", post(routes::platform::update))
        .route("/admin/platform/services", put(routes::platform::set_services))
        .route("/admin/platform/change", get(routes::platform::change))
        .route("/auth/oidc", get(routes::oidc::status))
        .route("/auth/oidc/start", get(routes::oidc::start))
        .route("/auth/oidc/callback", get(routes::oidc::callback))
        .route("/auth/saml/start", get(routes::company::start))
        .route("/auth/saml/metadata", get(routes::company::metadata))
        .route("/auth/saml/finish", get(routes::company::finish))
        .route("/me/identities", get(routes::oidc::list))
        .route("/me/identities/oidc", post(routes::oidc::link))
        .route("/me/identities/saml", post(routes::company::link_saml))
        .route("/me/identities/directory", post(routes::company::link_directory))
        .route("/me/identities/{id}", delete(routes::oidc::unlink))
        .route(
            "/me/pairings",
            get(routes::pairing::list).post(routes::pairing::create),
        )
        .route(
            "/me/pairings/{id}",
            get(routes::pairing::get).delete(routes::pairing::cancel),
        )
        .route(
            "/computers",
            get(routes::computers::list).post(routes::computers::connect),
        )
        .route("/computers/{id}/orders", get(routes::computers::told))
        .route(
            "/computer",
            put(routes::computers::tell).delete(routes::computers::leave),
        )
        .route("/computer/orders", get(routes::computers::orders))
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/window", post(routes::auth::window))
        .route("/auth/sessions", get(routes::auth::list_sessions))
        .route("/auth/sessions/{id}", delete(routes::auth::revoke_session))
        .route("/me", get(routes::me::get_me).patch(routes::me::update_me))
        .route("/me/password", put(routes::me::set_password))
        .route("/setup/hardware", get(routes::setup::hardware))
        .route("/me/two-factor", get(routes::two_factor::get_status))
        .route("/me/two-factor/setup", post(routes::two_factor::setup))
        .route("/me/two-factor/confirm", post(routes::two_factor::confirm))
        .route(
            "/me/two-factor/recovery-codes",
            post(routes::two_factor::regenerate),
        )
        .route("/me/two-factor/disable", post(routes::two_factor::disable))
        .route(
            "/workspaces",
            get(routes::workspaces::find).post(routes::workspaces::create),
        )
        .route("/me/avatar", put(routes::avatars::set_avatar))
        .route("/users/{id}/picture", get(routes::avatars::user_picture))
        .route(
            "/workspaces/{id}",
            axum::routing::patch(routes::avatars::update_workspace),
        )
        .route("/workspaces/{id}/icon", put(routes::avatars::set_workspace_icon))
        .route("/workspaces/{id}/members", get(routes::invitations::members))
        .route("/workspaces/{id}/findable", get(routes::invitations::find))
        .route("/workspaces/{id}/invitations", post(routes::invitations::invite))
        .route("/workspaces/{id}/knowledge", get(routes::team::list))
        .route("/workspaces/{id}/knowledge/search", get(routes::team::search))
        .route(
            "/workspaces/{id}/knowledge/{source_id}",
            delete(routes::team::remove),
        )
        .route("/admin/directory", get(routes::company::get_directory))
        .route("/admin/directory/groups", put(routes::company::put_groups))
        .route(
            "/admin/directory/key",
            post(routes::company::create_key).delete(routes::company::revoke_key),
        )
        .route("/admin/users", get(routes::team::accounts))
        .route("/admin/users/{id}/deactivate", post(routes::team::deactivate))
        .route("/admin/users/{id}/reactivate", post(routes::team::reactivate))
        .route("/admin/users/{id}/role", put(routes::roles::give))
        .route(
            "/admin/roles",
            get(routes::roles::list).post(routes::roles::create),
        )
        .route(
            "/admin/roles/{id}",
            put(routes::roles::update).delete(routes::roles::remove),
        )
        .route("/admin/audit", get(routes::team::audit_log))
        .route("/admin/audit/actions", get(routes::team::audit_actions))
        .route(
            "/workspaces/{id}/members/{user_id}",
            axum::routing::patch(routes::invitations::set_role).delete(routes::invitations::remove),
        )
        .route(
            "/invitations",
            get(routes::invitations::list_sent).post(routes::invitations::create),
        )
        .route("/invitations/{id}", delete(routes::invitations::revoke))
        .route("/invitations/{id}/link", post(routes::invitations::renew))
        .route("/invitations/preview", post(routes::invitations::preview))
        .route("/invitations/accept", post(routes::invitations::accept_new))
        .route("/me/invitations", get(routes::invitations::list_mine))
        .route("/me/invitations/accept", post(routes::invitations::accept_mine))
        .route("/runs", post(routes::runs::create).get(routes::runs::list))
        .route("/activity/runs", get(routes::activity::list))
        .route(
            "/vault/items",
            get(routes::vault::list).post(routes::vault::create),
        )
        .route(
            "/vault/items/{id}",
            get(routes::vault::get)
                .patch(routes::vault::update)
                .delete(routes::vault::delete),
        )
        .route(
            "/vault/import/live",
            get(routes::vault::live_sources).post(routes::vault::live_import),
        )
        .route("/vault/import/live/preview", post(routes::vault::live_preview))
        .route("/vault/export", post(routes::vault::export))
        .route(
            "/vault/purchase-rules",
            get(routes::purchases::list).post(routes::purchases::create),
        )
        .route("/vault/purchase-rules/{id}", delete(routes::purchases::delete))
        .route("/vault/purchases", get(routes::purchases::attempts))
        .route("/vault/card-limits", get(routes::purchases::card_limits))
        .route(
            "/vault/cards/{id}/limits",
            put(routes::purchases::set_card_limits),
        )
        .route(
            "/vault/sources",
            get(routes::vault_sources::list).post(routes::vault_sources::connect),
        )
        .route("/vault/sources/vaults", post(routes::vault_sources::vaults))
        .route("/vault/sources/{id}", delete(routes::vault_sources::disconnect))
        .route("/vault/sources/{id}/sync", post(routes::vault_sources::sync))
        .route("/card-issuers/catalog", get(routes::card_issuers::catalog))
        .route("/card-issuers/callback", get(routes::card_issuers::callback))
        .route(
            "/card-issuers",
            get(routes::card_issuers::list).post(routes::card_issuers::connect),
        )
        .route(
            "/card-issuers/{id}",
            put(routes::card_issuers::update).delete(routes::card_issuers::disconnect),
        )
        .route("/card-issuers/{id}/check", post(routes::card_issuers::check))
        .route(
            "/card-issuers/{id}/default",
            post(routes::card_issuers::make_default),
        )
        .route("/card-issuers/{id}/sign-in", post(routes::card_issuers::sign_in))
        .route("/card-issuers/{id}/billing", get(routes::card_issuers::billing))
        .route("/issued-cards", get(routes::card_issuers::cards))
        .route("/issued-cards/{id}/close", post(routes::card_issuers::close))
        .route("/vault/items/{id}/reveal", post(routes::vault::reveal))
        .route("/vault/items/{id}/code", post(routes::vault::code))
        .route("/vault/items/{id}/shares", post(routes::vault::share))
        .route(
            "/vault/items/{id}/shares/{user_id}",
            delete(routes::vault::unshare),
        )
        .route("/activity/runs/{id}", get(routes::activity::graph))
        .route("/runs/{id}/helpers", get(routes::activity::helpers))
        .route("/runs/recent", get(routes::runs::recent))
        .route("/runs/{id}", get(routes::runs::get).delete(routes::runs::delete))
        .route("/runs/{id}/answer", get(routes::runs::copy_answer))
        .route("/runs/{id}/links", post(routes::answer_links::create))
        .route("/me/answer-links", get(routes::answer_links::list))
        .route("/me/answer-links/{id}", delete(routes::answer_links::stop))
        .route("/shared/answer", post(routes::answer_links::open))
        .route("/runs/{id}/picture", get(routes::runs::answer_picture))
        .route("/runs/{id}/link", get(routes::runs::link_preview))
        .route("/runs/{id}/sources", get(routes::runs::run_sources))
        .route(
            "/runs/{id}/live",
            post(routes::live::read).put(routes::live::settle),
        )
        .route("/runs/{id}/press", post(routes::live::press))
        .route("/runs/{id}/app", post(routes::app_page::from_answer))
        .route("/runs/topics", get(routes::requests::topics))
        .route("/runs/search", get(routes::requests::search))
        .route("/runs/find", post(routes::requests::find))
        .route("/me/layouts/suggest", post(routes::requests::suggest_layouts))
        .route("/me/layouts", post(routes::me::create_layout))
        .route(
            "/me/layouts/{id}",
            put(routes::me::update_layout).delete(routes::me::delete_layout),
        )
        .route("/runs/board", get(routes::board::cards))
        .route("/runs/board/stream", get(routes::board::stream))
        .route("/runs/board/{card}", delete(routes::board::put_away))
        .route(
            "/runs/{id}/topic",
            post(routes::runs::refile).get(routes::board::topic),
        )
        .route("/runs/{id}/seen", post(routes::board::seen))
        .route("/runs/{id}/version", post(routes::runs::choose_version))
        .route(
            "/runs/{id}/compare",
            get(routes::runs::compared).post(routes::runs::compare_models),
        )
        .route("/runs/{id}/cancel", post(routes::runs::cancel))
        .route("/runs/{id}/slow", post(routes::work::report_slow))
        .route("/runs/{id}/pause", post(routes::runs::pause))
        .route("/runs/{id}/resume", post(routes::runs::resume))
        .route("/runs/{id}/urgent", axum::routing::put(routes::runs::set_urgent))
        .route(
            "/runs/{id}/accept-all",
            axum::routing::put(routes::runs::set_accept_all),
        )
        .route("/runs/{id}/retry", post(routes::runs::retry))
        .route("/runs/{id}/conclude", post(routes::runs::conclude))
        .route(
            "/runs/{id}/limits",
            axum::routing::patch(routes::runs::set_limits),
        )
        .route("/runs/{id}/steer", post(routes::runs::steer))
        .route("/tools", get(routes::agent::list_tools))
        .route(
            "/tool-grants/{id}",
            axum::routing::delete(routes::agent::revoke_grant),
        )
        .route(
            "/tools/{name}/policy",
            axum::routing::put(routes::agent::set_policy).delete(routes::agent::reset_policy),
        )
        .route("/agent/halt", axum::routing::put(routes::agent::set_agent_halted))
        .route(
            "/admin/agents/halt",
            axum::routing::put(routes::agent::set_instance_halted),
        )
        .route(
            "/admin/sandbox",
            get(routes::sandbox::get_settings).put(routes::sandbox::set_features),
        )
        .route("/features", get(routes::features::offered_to_all))
        .route("/features/{id}/ask", post(routes::features::ask_for))
        .route("/admin/features", get(routes::features::get_all))
        .route("/admin/features/{id}", put(routes::features::put_one))
        .route(
            "/admin/autonomy",
            get(routes::autonomy::get_settings).put(routes::autonomy::set_settings),
        )
        .route("/admin/autonomy/mode", put(routes::autonomy::set_mode))
        .route("/admin/sandbox/sites", put(routes::sandbox::set_sites))
        .route("/admin/sandbox/browser/try", post(routes::sandbox::try_browser))
        .route(
            "/admin/sandbox/machines",
            get(routes::sandbox_machines::list).post(routes::sandbox_machines::add),
        )
        .route(
            "/admin/sandbox/machines/{name}",
            delete(routes::sandbox_machines::remove),
        )
        .route("/admin/kits", get(routes::kits::get_kits))
        .route(
            "/admin/kits/{id}",
            post(routes::kits::install).delete(routes::kits::remove),
        )
        .route("/admin/sandbox/requests/{feature}", post(routes::sandbox::answer))
        .route(
            "/feature-requests",
            get(routes::sandbox::list_requests).post(routes::sandbox::ask),
        )
        .route("/proposals", get(routes::proposals::list))
        .route("/proposals/{id}", get(routes::proposals::get))
        .route("/proposals/{id}/accept", post(routes::proposals::accept))
        .route("/proposals/{id}/decline", post(routes::proposals::decline))
        .route("/proposals/{id}/ask", post(routes::proposals::ask))
        .route(
            "/trainings",
            get(routes::training::list).post(routes::training::start),
        )
        .route(
            "/teachings",
            get(routes::teaching::list).post(routes::teaching::start),
        )
        .route(
            "/teachings/{id}",
            get(routes::teaching::get)
                .patch(routes::teaching::rename)
                .delete(routes::teaching::remove),
        )
        .route("/teachings/{id}/stop", post(routes::teaching::stop))
        .route("/teachings/{id}/more", post(routes::teaching::more))
        .route("/teachings/{id}/send", post(routes::teaching::send))
        .route("/teachings/{id}/examples", post(routes::teaching::add))
        .route(
            "/teachings/{id}/examples/{example}",
            axum::routing::patch(routes::teaching::change),
        )
        .route("/robots", get(routes::robots::list).post(routes::robots::start))
        .route(
            "/robots/{id}",
            get(routes::robots::get)
                .patch(routes::robots::rename)
                .delete(routes::robots::remove),
        )
        .route("/robots/{id}/stop", post(routes::robots::stop))
        .route("/trainings/table", get(routes::training::table))
        .route(
            "/trainings/{id}",
            get(routes::training::get)
                .patch(routes::training::rename)
                .delete(routes::training::remove),
        )
        .route("/trainings/{id}/stop", post(routes::training::stop))
        .route("/trainings/{id}/predictions", post(routes::training::ask))
        .route("/workshop", get(routes::workshop::get))
        .route("/workshop/space", get(routes::workshop::space))
        .route("/workshop/work", post(routes::workshop::work))
        .route("/approvals", get(routes::agent::list_approvals))
        .route("/models/profiles", get(routes::billing::get_profiles))
        .route(
            "/models/profile",
            axum::routing::put(routes::billing::set_profile),
        )
        .route(
            "/models/profiles/{profile}/routes",
            axum::routing::put(routes::billing::set_routes),
        )
        .route("/models/uses", get(routes::billing::list_uses))
        .route("/models/uses/{use}/routes", put(routes::billing::set_use_routes))
        .route(
            "/models/prices",
            get(routes::billing::list_prices).post(routes::billing::add_price),
        )
        .route("/models/prices/{id}", delete(routes::billing::delete_price))
        .route(
            "/models/choice",
            get(routes::model_choice::get_choice)
                .put(routes::model_choice::keep_choice)
                .delete(routes::model_choice::clear_choice),
        )
        .route("/admin/models/settings", get(routes::model_choice::get_settings))
        .route(
            "/admin/models/choice",
            put(routes::model_choice::set_instance_choice),
        )
        .route(
            "/admin/models/code",
            put(routes::model_choice::set_code_on_performance),
        )
        .route(
            "/workspaces/{id}/model-choice",
            get(routes::model_choice::get_workspace_choice).put(routes::model_choice::set_workspace_choice),
        )
        .route(
            "/budgets",
            get(routes::billing::list_budgets).post(routes::billing::create_budget),
        )
        .route(
            "/budgets/{id}",
            axum::routing::patch(routes::billing::update_budget).delete(routes::billing::delete_budget),
        )
        .route("/usage", get(routes::billing::usage_days))
        .route(
            "/admin/currency",
            axum::routing::put(routes::billing::set_currency),
        )
        .route("/approvals/{id}/decide", post(routes::agent::decide_approval))
        .route("/runs/{id}/events", get(routes::runs::events_page))
        .route("/runs/{id}/events/stream", get(routes::runs::stream))
        .route("/runs/{id}/browser", get(routes::browser::get))
        .route("/runs/{id}/computer", get(routes::computers::sight))
        .route("/runs/{id}/browser/frames", get(routes::browser::frames))
        .route("/runs/{id}/browser/control", post(routes::browser::control))
        .route("/runs/{id}/browser/input", post(routes::browser::input))
        .route("/runs/{id}/browser/files/give", post(routes::browser_files::give))
        .route(
            "/runs/{id}/browser/files/drop",
            post(routes::browser_files::drop_them),
        )
        .route(
            "/browser/settings",
            get(routes::browser::get_settings).put(routes::browser::set_settings),
        )
        .route("/browser/recordings", delete(routes::browser::delete_recordings))
        .route(
            "/browser/sites",
            get(routes::browser::list_sites)
                .put(routes::browser::set_sites)
                .delete(routes::browser::forget_sites),
        )
        .route("/browser/sites/{id}", delete(routes::browser::forget_site))
        .route(
            "/voice/settings",
            get(routes::voice::get_settings).put(routes::voice::set_settings),
        )
        .route("/voice/system-told", post(routes::voice::tell_system))
        .route(
            "/voice/wake",
            get(routes::voice::get_wake)
                .put(routes::voice::set_wake)
                .delete(routes::voice::forget_wake),
        )
        .route("/voice/talk", get(routes::talks::get).put(routes::talks::set))
        .route("/voice/talks", post(routes::talks::begin))
        .route("/voice/talks/{ticket}", get(routes::talks::hold))
        .route("/calls/{id}", get(routes::calls::hold))
        .route("/voice/local", get(routes::voice::local))
        .route(
            "/voice/local/models/{id}",
            post(routes::voice::install).delete(routes::voice::remove),
        )
        .route("/providers/catalog", get(routes::providers::catalog_list))
        .route("/providers/test", post(routes::providers::test))
        .route("/providers/subscriptions", get(routes::subscriptions::info))
        .route(
            "/providers/chatgpt/sign-in",
            post(routes::subscriptions::chatgpt_start),
        )
        .route(
            "/providers/chatgpt/callback",
            get(routes::subscriptions::chatgpt_callback),
        )
        .route(
            "/providers/chatgpt/finish",
            get(routes::subscriptions::chatgpt_finish),
        )
        .route(
            "/providers/openrouter/connect",
            post(routes::subscriptions::openrouter_start),
        )
        .route(
            "/providers/openrouter/callback",
            get(routes::subscriptions::openrouter_callback),
        )
        .route(
            "/providers/openrouter/finish",
            post(routes::subscriptions::openrouter_finish),
        )
        .route(
            "/providers",
            get(routes::providers::list).post(routes::providers::create),
        )
        .route("/providers/order", axum::routing::put(routes::providers::order))
        .route(
            "/providers/{id}",
            axum::routing::patch(routes::providers::update).delete(routes::providers::delete),
        )
        .route("/providers/{id}/sharing", get(routes::providers::sharing))
        .route("/providers/{id}/left", get(routes::provider_left::left))
        .route("/providers/{id}/models", post(routes::providers::refresh_models))
        .route("/providers/{id}/voices", get(routes::providers::voices))
        .route("/conversations", get(routes::runs::conversations))
        .route(
            "/private-requests",
            get(routes::runs::private_requests).delete(routes::runs::delete_private_requests),
        )
        .route(
            "/private-requests/{conversation_id}",
            axum::routing::delete(routes::runs::delete_private_request),
        )
        .route("/conversations/{id}/messages", get(routes::runs::messages))
        .route("/framing", get(routes::framing::get))
        .route("/news", get(routes::news::get))
        .route("/home/{id}", get(routes::home::get))
        .route("/homes", get(routes::homes::list).post(routes::homes::create))
        .route(
            "/homes/{id}",
            axum::routing::patch(routes::homes::rename).delete(routes::homes::delete),
        )
        .route("/homes/{id}/hubs", post(routes::homes::add_hub))
        .route("/homes/{id}/hubs/{number}", delete(routes::homes::remove_hub))
        .route(
            "/homes/{id}/shares",
            get(routes::homes::shares).put(routes::homes::share),
        )
        .route("/homes/{id}/shares/{share_id}", delete(routes::homes::stop))
        .route("/homes/{id}/mine", delete(routes::homes::leave))
        .route(
            "/homes/{id}/devices",
            get(routes::homes::devices).put(routes::homes::arrange),
        )
        .route("/homes/{id}/command", post(routes::homes::command))
        .route("/kept-texts", post(routes::kept::create))
        .route(
            "/kept-texts/{id}",
            get(routes::kept::get).put(routes::kept::update),
        )
        .route("/home/{id}/command", post(routes::home::command))
        .route("/weather", get(routes::weather::get))
        .route("/weather/places", get(routes::weather::places))
        .route("/rates", get(routes::rates::get))
        .route("/places", get(routes::places::find))
        .route("/pages", get(routes::pages::list).post(routes::pages::create))
        .route("/values", get(routes::values::list).post(routes::values::create))
        .route(
            "/values/{id}",
            axum::routing::patch(routes::values::update).delete(routes::values::delete),
        )
        .route("/values/{id}/read", post(routes::values::read_again))
        .route("/values/try", post(routes::values::try_address))
        .route(
            "/pages/{id}",
            get(routes::pages::get)
                .patch(routes::pages::update)
                .delete(routes::pages::delete),
        )
        .route("/pages/{id}/tiles", post(routes::pages::add_tile))
        .route(
            "/pages/{id}/tiles/{tile_id}",
            axum::routing::patch(routes::pages::update_tile).delete(routes::pages::delete_tile),
        )
        .route(
            "/pages/{id}/tiles/{tile_id}/items",
            axum::routing::patch(routes::pages::change_item),
        )
        .route("/pages/{id}/tiles/{tile_id}/habits", get(routes::pages::habits))
        .route("/pages/{id}/people", get(routes::pages::people))
        .route(
            "/pages/{id}/tiles/{tile_id}/turn-notices",
            axum::routing::put(routes::pages::turn_notices),
        )
        .route("/pages/{id}/places", axum::routing::put(routes::pages::arrange))
        .route("/pages/{id}/versions", get(routes::pages::versions))
        .route(
            "/pages/{id}/versions/{version_id}/restore",
            post(routes::pages::restore),
        )
        .route(
            "/pages/{id}/picture",
            axum::routing::put(routes::pages::set_picture).delete(routes::pages::delete_picture),
        )
        .route(
            "/pages/{id}/picture/{picture_id}",
            get(routes::pages::get_picture),
        )
        .route(
            "/pages/{id}/shares",
            get(routes::page_sharing::list).put(routes::page_sharing::put),
        )
        .route(
            "/pages/{id}/shares/{share_id}",
            delete(routes::page_sharing::stop),
        )
        .route("/pages/{id}/leave", post(routes::page_sharing::leave))
        .route(
            "/pages/{id}/public",
            axum::routing::put(routes::page_sharing::publish).delete(routes::page_sharing::unpublish),
        )
        .route("/me/public-pages", get(routes::page_sharing::list_public))
        .route("/me/page-domains", get(routes::page_sharing::list_domains))
        .route("/shared/page", post(routes::page_sharing::visit))
        .route("/shared/page/{slug}", get(routes::page_sharing::head))
        .route("/shared/page-picture/{id}", get(routes::page_sharing::picture))
        .route("/tables", get(routes::tables::list).post(routes::tables::create))
        .route("/tables/search", get(routes::tables::search))
        .route("/tables/pins", get(routes::tables::pins))
        .route(
            "/tables/imports/{id}",
            get(routes::tables::get_import).delete(routes::tables::stop_import),
        )
        .route("/tables/imports/{id}/start", post(routes::tables::start_import))
        .route("/copies", get(routes::copies::list))
        .route("/copies/{id}", axum::routing::delete(routes::copies::forget))
        .route("/copies/{id}/stop", post(routes::copies::stop))
        .route("/copies/{id}/resume", post(routes::copies::resume))
        .route("/copies/{id}/ask", post(routes::copies::ask))
        .route("/tables/{id}/pin", axum::routing::put(routes::tables::pin))
        .route(
            "/tables/{id}",
            get(routes::tables::get)
                .patch(routes::tables::update)
                .delete(routes::tables::delete),
        )
        .route("/tables/{id}/fields", post(routes::tables::add_field))
        .route(
            "/tables/{id}/fields/{field_id}",
            axum::routing::patch(routes::tables::update_field).delete(routes::tables::delete_field),
        )
        .route("/tables/{id}/rows", post(routes::tables::save_rows))
        .route("/tables/{id}/rows/find", post(routes::tables::find_rows))
        .route("/tables/{id}/rows/delete", post(routes::tables::delete_rows))
        .route("/tables/{id}/rows/{row_id}", get(routes::tables::get_row))
        .route("/tables/{id}/summary", post(routes::tables::summary))
        .route("/tables/{id}/export", post(routes::tables::export))
        .route("/tables/{id}/views", post(routes::tables::create_view))
        .route(
            "/tables/{id}/views/{view_id}",
            axum::routing::patch(routes::tables::update_view).delete(routes::tables::delete_view),
        )
        .route("/packs", get(routes::packs::list).post(routes::packs::add))
        .route("/packs/read", post(routes::packs::read))
        .route("/packs/parts", get(routes::packs::parts))
        .route("/packs/make", post(routes::packs::make))
        .route("/packs/{id}", axum::routing::delete(routes::packs::remove))
        .route("/checks", get(routes::checks::list).post(routes::checks::add))
        .route("/checks/try", post(routes::checks::attempt))
        .route(
            "/checks/{id}",
            axum::routing::put(routes::checks::change).delete(routes::checks::delete),
        )
        .route("/checks/{id}/enabled", axum::routing::put(routes::checks::enable))
        .route("/attended-calls", get(routes::attended::list))
        .route(
            "/attended-calls/{id}",
            axum::routing::delete(routes::attended::forget),
        )
        .route("/attended-calls/{id}/leave", post(routes::attended::leave))
        .route("/attended-calls/{id}/keep", post(routes::attended::keep))
        .route("/goals", get(routes::goals::list).post(routes::goals::create))
        .route(
            "/goals/{id}",
            axum::routing::patch(routes::goals::change).delete(routes::goals::delete),
        )
        .route(
            "/tasks",
            get(routes::tasks::list_tasks).post(routes::tasks::create_task),
        )
        .route("/tasks/assignables", get(routes::tasks::assignables))
        .route(
            "/tasks/{id}",
            get(routes::tasks::get_task)
                .patch(routes::tasks::update_task)
                .delete(routes::tasks::delete_task),
        )
        .route("/tasks/{id}/events", get(routes::tasks::task_events))
        .route(
            "/tasks/{id}/work",
            post(routes::tasks::start_work).delete(routes::tasks::stop_work),
        )
        .route("/tasks/{id}/dependencies", post(routes::tasks::add_dependency))
        .route(
            "/tasks/{id}/dependencies/{depends_on}",
            delete(routes::tasks::remove_dependency),
        )
        .route("/tasks/{id}/links", post(routes::tasks::add_link))
        .route("/tasks/{id}/links/{link_id}", delete(routes::tasks::remove_link))
        .route("/tasks/{id}/reminders", post(routes::tasks::add_reminder))
        .route(
            "/tasks/{id}/reminders/{reminder_id}",
            delete(routes::tasks::remove_reminder),
        )
        .route(
            "/task-lists",
            get(routes::tasks::list_lists).post(routes::tasks::create_list),
        )
        .route(
            "/task-lists/{id}",
            axum::routing::patch(routes::tasks::update_list).delete(routes::tasks::delete_list),
        )
        .route(
            "/task-labels",
            get(routes::tasks::list_labels).post(routes::tasks::create_label),
        )
        .route(
            "/task-labels/{id}",
            axum::routing::patch(routes::tasks::update_label).delete(routes::tasks::delete_label),
        )
        .route("/notifications", get(routes::tasks::list_notifications))
        .route("/notifications/count", get(routes::tasks::count_notifications))
        .route("/notifications/computer", get(routes::notifications::computer))
        .route("/notifications/read", post(routes::tasks::mark_read))
        .route("/notifications/seen", post(routes::notifications::seen))
        .route(
            "/notifications/settings",
            get(routes::notifications::get_settings).put(routes::notifications::put_settings),
        )
        .route(
            "/notifications/devices",
            get(routes::notifications::list_devices).post(routes::notifications::add_device),
        )
        .route(
            "/notifications/devices/forget",
            post(routes::notifications::forget_device),
        )
        .route(
            "/notifications/devices/{id}",
            delete(routes::notifications::delete_device),
        )
        .route(
            "/notifications/phone",
            post(routes::notifications::register_phone).delete(routes::notifications::forget_phone),
        )
        .route("/notifications/test", post(routes::notifications::send_test))
        .route("/notifications/{id}", delete(routes::tasks::delete_notification))
        .route(
            "/notifications/{id}/reminders",
            post(routes::tasks::remind_notification),
        )
        .route("/subjects", get(routes::subjects::list))
        .route(
            "/subjects/{id}",
            get(routes::subjects::get).patch(routes::subjects::update),
        )
        .route("/subjects/{id}/read", post(routes::subjects::mark_read))
        .route(
            "/reminders",
            get(routes::subjects::list_reminders).post(routes::subjects::create_reminder),
        )
        .route("/reminders/{id}", delete(routes::subjects::delete_reminder))
        .route(
            "/notifications/{id}/deliveries",
            get(routes::notifications::deliveries),
        )
        .route(
            "/admin/outgoing-email",
            get(routes::outgoing::get_outgoing)
                .put(routes::outgoing::put_outgoing)
                .delete(routes::outgoing::delete_outgoing),
        )
        .route("/admin/settings", get(routes::instance_settings::get_all))
        .route(
            "/admin/settings/{unit}",
            put(routes::instance_settings::put_unit).delete(routes::instance_settings::delete_unit),
        )
        .route(
            "/admin/settings/signal/link",
            post(routes::instance_settings::start_signal_link),
        )
        .route(
            "/admin/settings/signal/link/finish",
            post(routes::instance_settings::finish_signal_link),
        )
        .route(
            "/admin/outgoing-email/test",
            post(routes::outgoing::test_outgoing),
        )
        .route(
            "/automations",
            get(routes::automations::list).post(routes::automations::create),
        )
        .route(
            "/me/brief",
            get(routes::brief::get)
                .put(routes::brief::set)
                .delete(routes::brief::remove),
        )
        .route("/automations/preview", post(routes::automations::preview))
        .route("/automations/calendar", get(routes::automations::calendar))
        .route(
            "/automations/time-zones",
            get(routes::automations::time_zones).post(routes::automations::follow_time_zone),
        )
        .route(
            "/automations/{id}",
            get(routes::automations::get)
                .put(routes::automations::update)
                .delete(routes::automations::delete),
        )
        .route(
            "/automations/{id}/paused",
            axum::routing::put(routes::automations::set_paused),
        )
        .route(
            "/automations/{id}/past-limits",
            put(routes::automations::set_past_limits),
        )
        .route("/automations/{id}/rules", put(routes::automations::set_rules))
        .route(
            "/automations/{id}/in-brief",
            put(routes::automations::set_in_brief),
        )
        .route("/automations/{id}/run", post(routes::automations::run_now))
        .route("/automations/{id}/ask", post(routes::automations::ask))
        .route(
            "/automations/{id}/script",
            get(routes::automations::script_versions),
        )
        .route(
            "/automations/{id}/script/{version_id}/approve",
            post(routes::automations::approve_script),
        )
        .route(
            "/automations/{id}/script/{version_id}/reject",
            post(routes::automations::reject_script),
        )
        .route(
            "/automations/{id}/proposals/{proposal_id}",
            post(routes::automations::answer_proposal),
        )
        .route(
            "/automations/{id}/script/always",
            put(routes::automations::set_script_always),
        )
        .route(
            "/automations/{id}/schedule",
            axum::routing::put(routes::automations::set_schedule),
        )
        .route("/automations/{id}/runs", get(routes::automations::runs))
        .route(
            "/automations/{id}/sign-ins",
            get(routes::automations::sign_ins).post(routes::automations::add_sign_in),
        )
        .route(
            "/automations/{id}/sign-ins/{sign_in_id}",
            delete(routes::automations::remove_sign_in),
        )
        .route(
            "/automations/{id}/webhook-secret",
            post(routes::automations::rotate_webhook_secret),
        )
        .route(
            "/automations/{id}/webhook-calls",
            get(routes::automations::webhook_calls),
        )
        .route(
            "/automations/{id}/webhook-test",
            post(routes::automations::test_webhook),
        )
        .route(
            "/automations/runs/{run_id}/retry",
            post(routes::automations::retry),
        )
        .route(
            "/automations/runs/{run_id}/cancel",
            post(routes::automations::cancel),
        )
        .route(
            "/automations/runs/{run_id}/now",
            post(routes::automations::start_now),
        )
        .route("/hooks/{id}", post(routes::automations::receive))
        .route("/hooks/{id}/{token}", post(routes::automations::receive_at))
        .route(
            "/ways-out",
            get(routes::ways_out::list).post(routes::ways_out::add),
        )
        .route(
            "/ways-out/{id}",
            axum::routing::patch(routes::ways_out::update).delete(routes::ways_out::delete),
        )
        .route("/ways-out/{id}/check", post(routes::ways_out::check))
        .route("/drives", get(routes::drives::list))
        .route("/drives/webdav", post(routes::drives::add_webdav))
        .route("/drives/s3", post(routes::drives::add_s3))
        .route("/drives/oauth", post(routes::drives::sign_in))
        .route(
            "/drives/{id}",
            axum::routing::patch(routes::drives::update).delete(routes::drives::delete),
        )
        .route("/drives/{id}/test", post(routes::drives::test))
        .route(
            "/drives/{id}/items",
            get(routes::drives::items).delete(routes::drives::delete_item),
        )
        .route("/drives/{id}/search", get(routes::drives::search))
        .route("/drives/{id}/content", get(routes::drives::content))
        .route("/drives/{id}/rename", post(routes::drives::rename))
        .route("/drives/{id}/import", post(routes::drives::import))
        .route("/drives/{id}/export", post(routes::drives::export))
        .route(
            "/drives/{id}/shares",
            get(routes::drives::shares).put(routes::drives::set_shares),
        )
        .route(
            "/backups",
            get(routes::backups::list).post(routes::backups::create),
        )
        .route("/backups/{id}", delete(routes::backups::delete))
        .route("/backups/{id}/restore", post(routes::backups::restore))
        .route("/files", get(routes::files::list))
        .route("/files/usage", get(routes::files::usage))
        .route(
            "/files/rules",
            get(routes::files::list_rules).post(routes::files::create_rule),
        )
        .route("/files/rules/preview", post(routes::files::preview_rule))
        .route(
            "/files/rules/{id}",
            axum::routing::put(routes::files::update_rule).delete(routes::files::delete_rule),
        )
        .route("/files/rules/{id}/run", post(routes::files::run_rule))
        .route("/files/sorting", get(routes::files::list_sorting))
        .route("/files/sorting/{id}", post(routes::files::decide_sorting))
        .route("/files/places", get(routes::files::file_places))
        .route("/files/on-this-day", get(routes::files::on_this_day))
        .route("/files/tidy", post(routes::files::tidy))
        .route("/files/trash/empty", post(routes::files::empty_trash))
        .route("/files/trash/uses", get(routes::files::trash_uses))
        .route("/files/links/{id}", delete(routes::files::revoke_link))
        .route("/files/signed/{id}", get(routes::files::signed))
        .route(
            "/files/{id}",
            get(routes::files::get)
                .patch(routes::files::update)
                .delete(routes::files::trash),
        )
        .route("/files/{id}/content", get(routes::files::content))
        .route("/files/{id}/picture", get(routes::files::picture))
        .route("/files/{id}/url", post(routes::files::sign_url))
        .route(
            "/files/{id}/favorite",
            axum::routing::put(routes::files::set_favorite),
        )
        .route("/files/arrange", post(routes::files::arrange))
        .route(
            "/folders/{id}/favorite",
            axum::routing::put(routes::files::set_folder_favorite),
        )
        .route("/files/{id}/restore", post(routes::files::restore))
        .route("/files/{id}/uses", get(routes::files::uses))
        .route("/files/{id}/gone", get(routes::files::gone))
        .route("/files/{id}/forever", delete(routes::files::delete_forever))
        .route("/files/{id}/versions", get(routes::files::versions))
        .route("/files/{id}/notes", get(routes::notes::around))
        .route("/files/{id}/notes/follow", get(routes::notes::follow))
        .route(
            "/files/{id}/comments",
            get(routes::notes::comments).post(routes::notes::comment),
        )
        .route("/files/{id}/together", post(routes::together::enter))
        .route("/files/together/{room}/changes", post(routes::together::change))
        .route("/files/together/{room}/saved", post(routes::together::saved))
        .route("/files/together/{room}/here", post(routes::together::here))
        .route("/files/together/{room}/events", get(routes::together::events))
        .route(
            "/files/comments/{id}",
            axum::routing::patch(routes::notes::change).delete(routes::notes::delete),
        )
        .route(
            "/files/{id}/versions/{version}/restore",
            post(routes::files::restore_version),
        )
        .route(
            "/files/{id}/versions/{version}",
            delete(routes::files::delete_version),
        )
        .route(
            "/files/{id}/links",
            get(routes::files::list_links).post(routes::files::create_link),
        )
        .route("/share/{token}", get(routes::files::shared))
        .route(
            "/folders",
            get(routes::files::list_folders).post(routes::files::create_folder),
        )
        .route(
            "/folders/{id}",
            axum::routing::patch(routes::files::update_folder).delete(routes::files::trash_folder),
        )
        .route("/folders/{id}/restore", post(routes::files::restore_folder))
        .route(
            "/admin/storage",
            get(routes::files::list_backends).post(routes::files::create_backend),
        )
        .route(
            "/admin/storage/migrations",
            get(routes::files::list_migrations).post(routes::files::start_migration),
        )
        .route(
            "/admin/storage/migrations/preview",
            post(routes::files::preview_migration),
        )
        .route(
            "/admin/storage/migrations/{id}/action",
            post(routes::files::act_on_migration),
        )
        .route("/admin/storage/{id}", delete(routes::files::delete_backend))
        .route("/admin/storage/{id}/test", post(routes::files::test_backend))
        .route(
            "/admin/storage/{id}/active",
            axum::routing::put(routes::files::activate_backend),
        )
        .route("/memory/status", get(routes::memory::status))
        .route("/memory/private", axum::routing::put(routes::memory::set_private))
        .route(
            "/memory/items",
            get(routes::memory::list_items).post(routes::memory::create_item),
        )
        .route(
            "/memory/items/{id}",
            axum::routing::patch(routes::memory::update_item).delete(routes::memory::forget_item),
        )
        .route("/memory/items/{id}/versions", get(routes::memory::versions))
        .route("/memory/items/{id}/provenance", get(routes::memory::provenance))
        .route("/memory/items/{id}/confirm", post(routes::memory::confirm))
        .route("/memory/items/{id}/resolve", post(routes::memory::resolve))
        .route("/memory/search", post(routes::memory::search_memory))
        .route("/memory/forget-all", post(routes::memory::forget_everything))
        .route(
            "/memory/contexts",
            get(routes::memory::list_contexts).post(routes::memory::create_context),
        )
        .route(
            "/memory/contexts/{id}",
            axum::routing::patch(routes::memory::update_context).delete(routes::memory::forget_context),
        )
        .route(
            "/memory/contexts/{id}/guidance",
            get(routes::guidance::get_topic).put(routes::guidance::set_topic),
        )
        .route(
            "/threads/{id}",
            get(routes::threads::get)
                .patch(routes::threads::rename)
                .delete(routes::threads::remove),
        )
        .route("/threads/{id}/mark", axum::routing::put(routes::threads::mark))
        .route("/workspaces/{id}/threads", get(routes::threads::list))
        .route("/workspaces/{id}/automations", get(routes::threads::automations))
        .route(
            "/workspaces/{id}/automations/{automation_id}/pause",
            post(routes::threads::pause_automation),
        )
        .route(
            "/workspaces/{id}/automations/{automation_id}/told",
            axum::routing::put(routes::threads::tell_of_automation),
        )
        .route(
            "/workspaces/{id}/automations/{automation_id}/in-brief",
            axum::routing::put(routes::threads::set_in_brief),
        )
        .route(
            "/workspaces/{id}/guidance",
            get(routes::guidance::get_space).put(routes::guidance::set_space),
        )
        .route("/memory/filing", get(routes::memory::filing))
        .route(
            "/memory/corrections",
            get(routes::memory::corrections).delete(routes::memory::forget_corrections),
        )
        .route(
            "/memory/corrections/{id}",
            delete(routes::memory::forget_correction),
        )
        .route(
            "/habits",
            get(routes::habits::list).delete(routes::habits::forget_all),
        )
        .route("/habits/{id}", delete(routes::habits::forget))
        .route("/habits/proposals", post(routes::habits::answer))
        .route("/memory/contexts/{id}/merge", post(routes::memory::merge_context))
        .route("/memory/contexts/{id}/split", post(routes::memory::split_context))
        .route(
            "/memory/contexts/{id}/events",
            get(routes::memory::context_events),
        )
        .route(
            "/memory/contexts/{id}/messages",
            get(routes::memory::context_messages),
        )
        .route(
            "/memory/folders",
            get(routes::kept_folders::list).post(routes::kept_folders::add),
        )
        .route("/memory/folders/{id}", delete(routes::kept_folders::remove))
        .route("/memory/folders/{id}/check", post(routes::kept_folders::check))
        .route(
            "/memory/tidy",
            get(routes::memory_tidy::list).post(routes::memory_tidy::look),
        )
        .route("/memory/tidy/{id}", post(routes::memory_tidy::answer))
        .route(
            "/memory/finds",
            get(routes::memory_finds::list).post(routes::memory_finds::look),
        )
        .route("/memory/finds/{id}", post(routes::memory_finds::answer))
        .route("/memory/finds/{id}/undo", post(routes::memory_finds::undo))
        .route("/memory/tidy/{id}/undo", post(routes::memory_tidy::undo))
        .route("/memory/sources", get(routes::memory::list_sources))
        .route("/memory/sources/note", post(routes::memory::add_note))
        .route(
            "/memory/sources/{id}",
            get(routes::memory::get_source).delete(routes::memory::forget_source),
        )
        .route(
            "/memory/sources/{id}/again",
            post(routes::memory::read_source_again),
        )
        .route("/memory/sources/{id}/chunks", get(routes::memory::source_chunks))
        .route(
            "/memory/sources/{id}/original",
            get(routes::memory::source_original),
        )
        .route(
            "/memory/sources/{id}/shared",
            axum::routing::put(routes::memory::share_source),
        )
        .route("/memory/graph", get(routes::memory::get_graph))
        .route("/memory/entities", get(routes::memory::list_entities))
        .route(
            "/memory/entities/{id}",
            axum::routing::patch(routes::memory::update_entity).delete(routes::memory::delete_entity),
        )
        .route("/memory/relations", post(routes::memory::create_relation))
        .route("/memory/relations/{id}", delete(routes::memory::delete_relation))
        .route("/memory/export", get(routes::memory::export_memory))
        .route(
            "/people",
            get(routes::memory::list_people).post(routes::memory::create_person),
        )
        .route("/people/duplicates", get(routes::memory::people_duplicates))
        .route("/people/birthdays", get(routes::memory::birthdays))
        .route(
            "/people/{id}",
            get(routes::memory::get_person).patch(routes::memory::update_person),
        )
        .route("/people/{id}/merge", post(routes::memory::merge_person))
        .route(
            "/admin/embeddings",
            get(routes::memory::get_embeddings).put(routes::memory::set_embeddings),
        )
        .route(
            "/admin/embeddings/models/{id}",
            post(routes::memory::install_model).delete(routes::memory::remove_model),
        )
        .route(
            "/admin/embeddings/models/{id}/cancel",
            post(routes::memory::cancel_model),
        )
        .route("/admin/local-models", get(routes::local_models::get))
        .route(
            "/admin/local-models/catalog",
            get(routes::local_models::list_catalog),
        )
        .route(
            "/admin/local-models/settings",
            put(routes::local_models::set_settings),
        )
        .route("/admin/local-models/models", post(routes::local_models::install))
        .route(
            "/admin/local-models/models/{name}",
            delete(routes::local_models::remove),
        )
        .route(
            "/admin/local-models/models/{name}/settings",
            get(routes::local_models::model_settings).put(routes::local_models::set_model_settings),
        )
        .route(
            "/admin/local-models/installs/{name}",
            delete(routes::local_models::cancel),
        )
        .layer(RequestBodyLimitLayer::new(1024 * 1024));

    // Documents, memory imports and recordings are larger than ordinary requests.
    let large = Router::new()
        .route("/memory/sources/upload", post(routes::memory::upload_source))
        .route("/workspaces/{id}/knowledge/upload", post(routes::team::upload))
        .route("/memory/import", post(routes::memory::import_memory))
        .route("/contacts/file", post(routes::contacts::import))
        .route("/bank/file/look", post(routes::bank::look))
        .route("/bank/file", post(routes::bank::import))
        // A file to make a table of.
        .route(
            "/tables/imports",
            get(routes::tables::imports).post(routes::tables::receive_file),
        )
        // An OpenAPI document given as a file can come with these.
        .route("/apis", get(routes::apis::list).post(routes::apis::create))
        .route(
            "/apis/{id}",
            axum::routing::patch(routes::apis::update).delete(routes::apis::delete),
        )
        .route("/vault/import/preview", post(routes::vault::import_preview))
        .route("/vault/import", post(routes::vault::import))
        // A file of a computer, in base64 (ADR-0144).
        .route("/computer/answers", post(routes::computers::answer))
        // Incoming mail for Relaynest (ADR-0074), as large as Relaynest accepts.
        .route(
            "/relaynest/api/webhooks/{*rest}",
            post(routes::addresses::webhook),
        )
        .layer(axum::extract::DefaultBodyLimit::max(LARGE_BODY_BYTES))
        .layer(RequestBodyLimitLayer::new(LARGE_BODY_BYTES));
    // GitHub's deliveries (ADR-0078): up to 2 MiB, checked against the app's secret.
    let github_hooks = Router::new()
        .route("/github/webhook", post(routes::github::receive))
        .layer(axum::extract::DefaultBodyLimit::max(
            bragnan_github::webhook::MAX_BODY,
        ))
        .layer(RequestBodyLimitLayer::new(bragnan_github::webhook::MAX_BODY));
    // A company directory (ADR-0208): a group with all its people, and the signed answer of a sign-in.
    let company = Router::new()
        .route("/auth/saml/acs", post(routes::company::answer))
        .route(
            "/scim/v2/Users",
            get(routes::scim::list_users).post(routes::scim::add_user),
        )
        .route(
            "/scim/v2/Users/{id}",
            get(routes::scim::get_user)
                .put(routes::scim::replace_user)
                .patch(routes::scim::patch_user)
                .delete(routes::scim::remove_user),
        )
        .route(
            "/scim/v2/Groups",
            get(routes::scim::list_groups).post(routes::scim::add_group),
        )
        .route(
            "/scim/v2/Groups/{id}",
            get(routes::scim::get_group)
                .put(routes::scim::replace_group)
                .patch(routes::scim::patch_group)
                .delete(routes::scim::remove_group),
        )
        .route(
            "/scim/v2/ServiceProviderConfig",
            get(routes::scim::service_provider),
        )
        .route("/scim/v2/ResourceTypes", get(routes::scim::resource_types))
        .layer(axum::extract::DefaultBodyLimit::max(routes::company::MAX_BODY))
        .layer(RequestBodyLimitLayer::new(routes::company::MAX_BODY));
    let large = large.merge(github_hooks).merge(company);
    let api = api.merge(large).layer(TimeoutLayer::with_status_code(
        http::StatusCode::REQUEST_TIMEOUT,
        Duration::from_secs(60),
    ));

    // File uploads are streamed to a staging file that enforces BRAGNAN_MAX_UPLOAD_MB itself.
    let uploads = Router::new()
        .route("/files/upload", post(routes::files::upload))
        .route("/drives/{id}/upload", post(routes::drives::upload))
        .route(
            "/runs/{id}/browser/files",
            post(routes::browser_files::from_device),
        )
        .route(
            "/runs/{id}/browser/files/stored",
            post(routes::browser_files::from_files),
        )
        .route("/admin/terminal/{id}/files", post(routes::terminal::receive))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .layer(RequestBodyLimitLayer::new(
            usize::try_from(state.cfg.files.max_upload_bytes).unwrap_or(usize::MAX),
        ))
        .layer(TimeoutLayer::with_status_code(
            http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(3600),
        ));
    let api = api.merge(uploads);

    // What listens and speaks: a small server without a graphics card takes about as long as the person spoke.
    let speech = Router::new()
        .route("/voice/transcribe", post(routes::voice::transcribe))
        .route("/voice/speak", post(routes::voice::speak))
        .route("/voice/interpret", post(routes::voice::interpret))
        .route(
            "/voice/local/models/{id}/benchmark",
            post(routes::voice::benchmark),
        )
        .layer(axum::extract::DefaultBodyLimit::max(LARGE_BODY_BYTES))
        .layer(RequestBodyLimitLayer::new(LARGE_BODY_BYTES))
        .layer(TimeoutLayer::with_status_code(
            http::StatusCode::REQUEST_TIMEOUT,
            routes::voice::ANSWERS_WITHIN,
        ));
    let api = api.merge(speech);

    // Avatars and workspace pictures: read whole (they are small), then re-encoded.
    let pictures = Router::new()
        .route("/me/picture", put(routes::avatars::set_my_picture))
        .route(
            "/workspaces/{id}/picture",
            get(routes::avatars::workspace_picture).put(routes::avatars::set_workspace_picture),
        )
        .layer(axum::extract::DefaultBodyLimit::disable())
        .layer(RequestBodyLimitLayer::new(
            bragnan_files::picture::MAX_UPLOAD_BYTES,
        ))
        .layer(TimeoutLayer::with_status_code(
            http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(120),
        ));
    let api = api.merge(pictures);

    // Imports from other agents (ADR-0055): archives are streamed like file uploads, and a run
    // copies many files, so both may take long.
    let agent_imports = Router::new()
        .route(
            "/imports",
            get(routes::imports::list).post(routes::imports::create),
        )
        .route(
            "/imports/{id}",
            get(routes::imports::get).delete(routes::imports::cancel),
        )
        .route("/imports/{id}/run", post(routes::imports::run))
        .route("/imports/{id}/ask", post(routes::imports::ask))
        .route("/imports/{id}/undo", post(routes::imports::undo))
        .route(
            "/imports/{id}/archive",
            get(routes::imports::archive).delete(routes::imports::forget_archive),
        )
        .route("/imports/conversations", get(routes::imports::conversations))
        .route(
            "/imports/conversations/{id}/messages",
            get(routes::imports::conversation_messages),
        )
        .route(
            "/imports/remote",
            get(routes::imports::list_remotes).post(routes::imports::create_remote),
        )
        .route("/imports/remote/{id}", delete(routes::imports::cancel_remote))
        .route(
            "/imports/remote/{id}/host-key",
            post(routes::imports::remote_host_key),
        )
        .route("/imports/remote/{id}/fetch", post(routes::imports::fetch_remote))
        .route("/imports/remote/{id}/start", post(routes::imports::start_remote))
        .route("/imports/{id}/digest/pause", post(routes::imports::pause_digest))
        .route(
            "/imports/{id}/digest/resume",
            post(routes::imports::resume_digest),
        )
        .route(
            "/imports/{id}/digest/cancel",
            post(routes::imports::cancel_digest),
        )
        .layer(axum::extract::DefaultBodyLimit::disable())
        .layer(RequestBodyLimitLayer::new(
            usize::try_from(
                state
                    .cfg
                    .files
                    .max_upload_bytes
                    .max(bragnan_agent::imports::MAX_ARCHIVE),
            )
            .unwrap_or(usize::MAX),
        ))
        .layer(TimeoutLayer::with_status_code(
            http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(3600),
        ));
    let api = api.merge(agent_imports);

    // What the browser extension shares: text and a screenshot as base64 JSON.
    let clips = Router::new()
        .route("/clips", post(routes::clips::create))
        .layer(axum::extract::DefaultBodyLimit::max(routes::clips::MAX_BODY))
        .layer(RequestBodyLimitLayer::new(routes::clips::MAX_BODY))
        .layer(TimeoutLayer::with_status_code(
            http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(120),
        ));
    let api = api.merge(clips);

    // App packages (up to 50 MB).
    let packages = Router::new()
        .route("/admin/apps/packages", post(routes::apps::add_package))
        .route("/registry/submissions", post(routes::registry::submit))
        .layer(axum::extract::DefaultBodyLimit::max(
            bragnan_apps::package::MAX_PACKAGE_BYTES + 1024,
        ))
        .layer(RequestBodyLimitLayer::new(
            bragnan_apps::package::MAX_PACKAGE_BYTES + 1024,
        ))
        .layer(TimeoutLayer::with_status_code(
            http::StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(300),
        ));
    let api = api.merge(packages);

    let hsts = state.cfg.secure_cookies();
    let metrics = state.cfg.metrics_enabled;
    let app = Router::new()
        .route("/healthz", get(routes::health::liveness))
        .route("/readyz", get(routes::health::readiness))
        .route("/.well-known/bragnan", get(routes::pairing::discovery))
        .route("/api/openapi.json", get(openapi::serve))
        .nest(
            "/api/v1",
            api.layer(middleware::from_fn_with_state(state.clone(), api_rate_limit)),
        )
        .layer(middleware::from_fn_with_state(state.clone(), other_domain::note))
        .layer(middleware::from_fn(move |req, next| security_headers(req, next, hsts)))
        .layer(
            ServiceBuilder::new()
                .layer(SetSensitiveRequestHeadersLayer::new([header::AUTHORIZATION, header::COOKIE]))
                .layer(SetRequestIdLayer::new(REQUEST_ID, MakeRequestUuid))
                .layer(
                    TraceLayer::new_for_http().make_span_with(|req: &Request| {
                        let id = req
                            .headers()
                            .get(REQUEST_ID)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or_default();
                        tracing::info_span!("http", method = %req.method(), path = %logged_path(req.uri().path()), request_id = %id)
                    }),
                )
                .layer(PropagateRequestIdLayer::new(REQUEST_ID)),
        );
    let app = if metrics {
        app.layer(middleware::from_fn_with_state(state.clone(), metrics::track))
    } else {
        app
    };
    app.with_state(state)
}

/// A path as it is logged: the address of a webhook may end with its secret (ADR-0264).
fn logged_path(path: &str) -> std::borrow::Cow<'_, str> {
    match path
        .strip_prefix("/api/v1/hooks/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((id, _)) => format!("/api/v1/hooks/{id}/…").into(),
        None => path.into(),
    }
}

/// Refuses a client address that makes more than `BRAGNAN_API_RATE_LIMIT` requests a minute.
async fn api_rate_limit(
    State(state): State<AppState>,
    auth::ClientMeta(meta): auth::ClientMeta,
    req: Request,
    next: Next,
) -> Response {
    if let Some(limiter) = &state.api_limiter
        && !limiter.check(meta.ip.as_deref().unwrap_or("unknown"))
    {
        let mut res = error::ApiError::from(bragnan_core::Error::new(
            bragnan_core::ErrorKind::RateLimited,
            "Too many requests. Try again in a minute.",
        ))
        .into_response();
        res.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return res;
    }
    next.run(req).await
}

/// Conservative security headers for a JSON API (the web app sets its own CSP).
async fn security_headers(req: Request, next: Next, hsts: bool) -> Response {
    let is_api = req.uri().path().starts_with("/api/");
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    // A handler may set stricter or more specific framing and CSP (file contents do).
    if !h.contains_key(header::X_FRAME_OPTIONS) {
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    }
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    if !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        );
    }
    // App interface files set `cross-origin`: they are loaded by a sandboxed (opaque) origin.
    let corp = HeaderName::from_static("cross-origin-resource-policy");
    if !h.contains_key(&corp) {
        h.insert(corp, HeaderValue::from_static("same-origin"));
    }
    if is_api {
        // `no-transform` keeps compressing proxies from buffering event streams.
        h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-transform"),
        );
    }
    if hsts {
        h.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    res
}

#[cfg(test)]
mod tests {
    use super::logged_path;

    #[test]
    fn the_secret_of_an_address_is_never_logged() {
        assert_eq!(logged_path("/api/v1/hooks/17/a-secret"), "/api/v1/hooks/17/…");
        assert_eq!(logged_path("/api/v1/hooks/17"), "/api/v1/hooks/17");
        assert_eq!(logged_path("/api/v1/tasks/17/done"), "/api/v1/tasks/17/done");
    }
}
