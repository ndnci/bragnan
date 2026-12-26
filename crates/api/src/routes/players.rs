//! What the pages of the web app may show in a frame (ADR-0180). The app asks before it serves a page, to write it
//! in its security policy.

use axum::{Json, extract::State};
use bragnan_core::players;
use serde::Serialize;
use utoipa::ToSchema;

use crate::state::AppState;

#[derive(Serialize, ToSchema)]
pub struct Players {
    /// The addresses of the players an answer can open; none while `outside_media` is off.
    pub origins: Vec<String>,
}

#[utoipa::path(get, operation_id = "listPlayers", path = "/api/v1/players", tag = "domains",
    description = "The addresses the pages of this instance may show in a frame: the players of videos and sounds of \
                   other platforms. Public: the policy of every page says the same.",
    responses((status = 200, body = Players)))]
pub async fn list(State(state): State<AppState>) -> Json<Players> {
    let on = state.cfg.features.has(players::FEATURE);
    Json(Players {
        origins: if on {
            players::origins(&state.cfg.video_sites)
        } else {
            Vec::new()
        },
    })
}
