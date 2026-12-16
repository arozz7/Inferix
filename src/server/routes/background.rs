//! POST /v1/images/background-removal — a transparent PNG of a picture's subject. Runs on
//! the CPU, so the loaded models stay where they are.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use serde_json::json;

use super::images::{error, read_parts};
use crate::server::media::cutout::{prepare_cutout, Cutter};
use crate::server::media::cutout_process::Rembg;
use crate::server::media::images::Rejected;
use crate::server::AppState;

/// `POST /v1/images/background-removal`
pub async fn create(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let parts = match read_parts(form).await {
        Ok(parts) => parts,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    let config = Arc::clone(&state.base_config);
    // Turning a large photograph upright takes a while.
    let checked = tokio::task::spawn_blocking(move || prepare_cutout(parts, &config.media)).await;
    let picture = match checked {
        Ok(Ok(picture)) => picture,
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
    let Some(cutter) = Rembg::from_config(&state.base_config.media.background) else {
        return not_configured();
    };
    tracing::info!(bytes = picture.len(), "background removal request");

    match cutter.cut(picture).await {
        Ok(cut) => {
            let size = imagesize::blob_size(&cut).ok();
            let created = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs());
            Json(json!({
                "created": created,
                "data": [{
                    "b64_json": base64::engine::general_purpose::STANDARD.encode(&cut),
                    "width": size.as_ref().map(|s| s.width),
                    "height": size.as_ref().map(|s| s.height),
                }],
            }))
            .into_response()
        }
        Err(e) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "background removal request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
    }
}

fn not_configured() -> Response {
    error(
        StatusCode::NOT_FOUND,
        "invalid_request_error",
        "background removal is not configured on this server",
    )
}
