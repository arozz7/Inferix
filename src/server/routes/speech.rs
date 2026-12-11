//! POST /v1/audio/speech — speech from Kokoro, run on the CPU. The GPU is not touched,
//! so the loaded models stay where they are.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::server::media::images::Rejected;
use crate::server::media::speech;
use crate::server::media::speech_process::speak;
use crate::server::AppState;

/// `POST /v1/audio/speech`
pub async fn create(State(state): State<AppState>, body: Bytes) -> Response {
    let config = &state.base_config.media.speech;
    let job = match speech::prepare(&body, config) {
        Ok(job) => job,
        Err(Rejected::NotConfigured) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "speech is not configured on this server",
            )
        }
        Err(Rejected::Invalid(message)) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
    };
    tracing::info!(
        model = job.model(),
        voice = %job.voice,
        speed = job.speed,
        characters = job.text.len(),
        "speech request"
    );

    match speak(config, &job).await {
        Ok(sound) => ([(header::CONTENT_TYPE, "audio/wav")], sound).into_response(),
        Err(e) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "speech request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
    }
}

fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"message": message, "type": kind}})),
    )
        .into_response()
}
