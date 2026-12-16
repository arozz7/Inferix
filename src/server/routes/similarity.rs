//! POST /v1/images/similarity — how alike pictures look. Runs on the CPU, so the loaded
//! models stay where they are.

use std::sync::Arc;

use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use super::images::{error, read_parts};
use crate::server::media::images::Rejected;
use crate::server::media::similarity::{compare, prepare};
use crate::server::media::similarity_process::Dino;
use crate::server::AppState;

/// `POST /v1/images/similarity`
pub async fn create(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let parts = match read_parts(form).await {
        Ok(parts) => parts,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    let config = Arc::clone(&state.base_config);
    // Turning large photographs upright takes a while.
    let checked = tokio::task::spawn_blocking(move || prepare(parts, &config.media)).await;
    let job = match checked {
        Ok(Ok(job)) => job,
        Ok(Err(Rejected::NotConfigured)) => return not_configured(),
        Ok(Err(Rejected::Invalid(message))) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
        Err(e) => {
            return error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "api_error",
                &e.to_string(),
            )
        }
    };
    let settings = &state.base_config.media.similarity;
    let Some(scorer) = Dino::from_config(settings) else {
        return not_configured();
    };
    tracing::info!(candidates = job.candidates.len(), "similarity request");

    match compare(&scorer, &job, &settings.name).await {
        Ok(reply) => Json(reply).into_response(),
        Err(e) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "similarity request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
    }
}

fn not_configured() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "picture similarity is not configured on this server",
    )
}
