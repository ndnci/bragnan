//! OpenAPI document (source for the generated TypeScript SDK in packages/sdk).

use axum::Json;
use utoipa::OpenApi;

use crate::{error, routes};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Bragnan API",
        description = "An open-source personal AI that remembers, works, learns and lives on your own infrastructure.",
        license(name = "Apache-2.0", identifier = "Apache-2.0")
    ),
    paths(
        routes::health::liveness,
        routes::health::readiness,
        routes::setup::status,
        routes::setup::bootstrap,
        routes::auth::login,
        routes::auth::logout,
        routes::auth::list_sessions,
        routes::auth::revoke_session,
        routes::me::get_me,
        routes::me::update_me,
        routes::workspaces::create,
        routes::runs::create,
        routes::runs::list,
        routes::runs::get,
        routes::runs::cancel,
        routes::runs::pause,
        routes::runs::resume,
        routes::runs::steer,
        routes::memory::status,
        routes::memory::set_private,
        routes::memory::list_items,
        routes::memory::create_item,
        routes::memory::update_item,
        routes::memory::forget_item,
        routes::memory::versions,
        routes::memory::provenance,
        routes::memory::confirm,
        routes::memory::resolve,
        routes::memory::search_memory,
        routes::memory::forget_everything,
        routes::memory::list_contexts,
        routes::memory::create_context,
        routes::memory::update_context,
        routes::memory::forget_context,
        routes::memory::merge_context,
        routes::memory::split_context,
        routes::memory::context_events,
        routes::memory::context_messages,
        routes::memory::list_sources,
        routes::memory::upload_source,
        routes::memory::add_note,
        routes::memory::get_source,
        routes::memory::forget_source,
        routes::memory::source_chunks,
        routes::memory::source_original,
        routes::memory::share_source,
        routes::memory::get_graph,
        routes::memory::list_entities,
        routes::memory::update_entity,
        routes::memory::delete_entity,
        routes::memory::create_relation,
        routes::memory::delete_relation,
        routes::memory::list_people,
        routes::memory::create_person,
        routes::memory::get_person,
        routes::memory::update_person,
        routes::memory::people_duplicates,
        routes::memory::merge_person,
        routes::memory::birthdays,
        routes::memory::export_memory,
        routes::memory::import_memory,
        routes::memory::get_embeddings,
        routes::memory::set_embeddings,
        routes::tasks::list_tasks,
        routes::tasks::create_task,
        routes::tasks::get_task,
        routes::tasks::update_task,
        routes::tasks::delete_task,
        routes::tasks::task_events,
        routes::tasks::add_dependency,
        routes::tasks::remove_dependency,
        routes::tasks::add_link,
        routes::tasks::remove_link,
        routes::tasks::add_reminder,
        routes::tasks::remove_reminder,
        routes::tasks::assignables,
        routes::tasks::list_lists,
        routes::tasks::create_list,
        routes::tasks::update_list,
        routes::tasks::delete_list,
        routes::tasks::list_labels,
        routes::tasks::create_label,
        routes::tasks::update_label,
        routes::tasks::delete_label,
        routes::tasks::list_notifications,
        routes::tasks::count_notifications,
        routes::tasks::mark_read,
        routes::tasks::delete_notification,
        routes::notifications::get_settings,
        routes::notifications::put_settings,
        routes::notifications::list_devices,
        routes::notifications::add_device,
        routes::notifications::delete_device,
        routes::notifications::forget_device,
        routes::notifications::send_test,
        routes::automations::list,
        routes::automations::create,
        routes::automations::preview,
        routes::automations::get,
        routes::automations::update,
        routes::automations::delete,
        routes::automations::set_paused,
        routes::automations::run_now,
        routes::automations::runs,
        routes::automations::retry,
        routes::automations::cancel,
        routes::automations::rotate_webhook_secret,
        routes::automations::receive,
        routes::agent::list_tools,
        routes::agent::set_policy,
        routes::agent::reset_policy,
        routes::agent::set_agent_halted,
        routes::agent::set_instance_halted,
        routes::agent::list_approvals,
        routes::agent::decide_approval,
        routes::billing::get_profiles,
        routes::billing::set_profile,
        routes::billing::set_routes,
        routes::billing::list_prices,
        routes::billing::add_price,
        routes::billing::delete_price,
        routes::billing::list_budgets,
        routes::billing::create_budget,
        routes::billing::update_budget,
        routes::billing::delete_budget,
        routes::billing::usage_days,
        routes::billing::set_currency,
        routes::runs::events_page,
        routes::runs::stream,
        routes::runs::conversations,
        routes::runs::messages,
        routes::providers::catalog_list,
        routes::providers::list,
        routes::providers::create,
        routes::providers::update,
        routes::providers::delete,
        routes::providers::refresh_models,
    ),
    components(schemas(error::Problem, error::ProblemField)),
    tags(
        (name = "health", description = "Liveness and readiness probes"),
        (name = "setup", description = "First-run bootstrap"),
        (name = "auth", description = "Authentication and sessions"),
        (name = "profile", description = "The current user, agent and workspaces"),
        (name = "workspaces", description = "Personal, family and team workspaces"),
        (name = "runs", description = "Agent runs, live events and conversations"),
        (name = "agent", description = "Tools, permissions, approvals and kill switches"),
        (name = "billing", description = "Model profiles, prices, usage and budgets"),
        (name = "providers", description = "Model providers (bring your own key or local models)"),
        (name = "memory", description = "Memory, contexts, documents and the knowledge graph"),
        (name = "people", description = "People the user knows: cards, birthdays, duplicates"),
        (name = "tasks", description = "Tasks, lists and projects, labels, dependencies, links and reminders"),
        (name = "notifications", description = "The notification inbox, delivery settings and Web Push devices"),
        (name = "automations", description = "Scheduled, event and webhook automations, their runs and history"),
    )
)]
pub struct ApiDoc;

pub async fn serve() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Generated clients key operations by id; a duplicate silently merges two endpoints' types.
    #[test]
    fn operation_ids_are_present_and_unique() {
        let doc = ApiDoc::openapi();
        let mut seen = HashSet::new();
        for (path, item) in &doc.paths.paths {
            let ops = [&item.get, &item.post, &item.put, &item.patch, &item.delete];
            for op in ops.into_iter().flatten() {
                let id = op
                    .operation_id
                    .clone()
                    .unwrap_or_else(|| panic!("{path}: missing operation_id"));
                assert!(seen.insert(id.clone()), "{path}: duplicate operation_id {id}");
            }
        }
    }
}
