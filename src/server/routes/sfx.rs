//! POST /v1/audio/sfx — sound effects from Stable Audio Open, which takes the GPU for the
//! job like an image model does.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::json;

use crate::server::media::images::Rejected;
use crate::server::media::sfx::{self, SfxJob};
use crate::server::media::sfx_process::Clip;
use crate::server::AppState;

/// `POST /v1/audio/sfx`
pub async fn create(State(state): State<AppState>, body: Bytes) -> Response {
    let seed = (uuid::Uuid::new_v4().as_u128() % i32::MAX as u128) as i64;
    let job = match sfx::prepare(&body, &state.base_config.media.sfx, seed) {
        Ok(job) => job,
        Err(Rejected::NotConfigured) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "sound effects are not configured on this server",
            )
        }
        Err(Rejected::Invalid(message)) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
    };
    tracing::info!(
        seed = job.seed,
        seconds = %job.body["duration_seconds"],
        steps = %job.body["steps"],
        "sound effect request"
    );

    // On its own task: a client that gives up must not leave the GPU half switched.
    let job_seed = job.seed;
    match tokio::spawn(run(state, job)).await {
        Ok(Ok(clip)) => (
            [
                (header::CONTENT_TYPE, "audio/wav".to_string()),
                (
                    header::HeaderName::from_static("x-seed"),
                    clip.seed.unwrap_or(job_seed).to_string(),
                ),
            ],
            clip.wav,
        )
            .into_response(),
        Ok(Err(e)) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "sound effect request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            &e.to_string(),
        ),
    }
}

async fn run(state: AppState, job: SfxJob) -> anyhow::Result<Clip> {
    let sfx = &state.base_config.media.sfx;
    let timeout = Duration::from_secs(sfx.request_timeout_secs);
    let model = sfx.model(job.model);
    let body = job.body.clone();
    state
        .gpu
        .run(&state, &model, |process| {
            async move { process.sound()?.generate(&body, timeout).await }.boxed()
        })
        .await
}

fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"message": message, "type": kind}})),
    )
        .into_response()
}
