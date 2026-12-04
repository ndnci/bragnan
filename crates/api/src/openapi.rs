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
        (name = "providers", description = "Model providers (bring your own key or local models)"),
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
