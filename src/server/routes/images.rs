//! POST /v1/images/generations — images from `sd-server`, which takes the GPU for the job.

use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::{json, Value};

use crate::server::media::images::{self, ImageJob, Rejected};
use crate::server::AppState;

/// `POST /v1/images/generations`
pub async fn generations(State(state): State<AppState>, body: axum::body::Bytes) -> Response {
    let random_seed = (uuid::Uuid::new_v4().as_u128() % i32::MAX as u128) as i64;
    let job = match images::prepare(&body, &state.base_config.media, random_seed) {
        Ok(job) => job,
        Err(Rejected::NotConfigured) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "image generation is not configured on this server",
            )
        }
        Err(Rejected::Invalid(message)) => {
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message)
        }
    };
    tracing::info!(
        model = %job.model.name,
        seed = job.seed,
        width = job.width,
        height = job.height,
        "image request"
    );

    // On its own task: a client that gives up must not leave the GPU half switched.
    match tokio::spawn(run(state, job)).await {
        Ok(Ok(reply)) => Json(reply).into_response(),
        Ok(Err(e)) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "image request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            &e.to_string(),
        ),
    }
}

async fn run(state: AppState, job: ImageJob) -> anyhow::Result<Value> {
    let timeout = Duration::from_secs(state.base_config.media.request_timeout_secs);
    let body = job.body.clone();
    let answer = state
        .gpu
        .run(&state, &job.model, |process| {
            async move { process.generate(&body, timeout).await }.boxed()
        })
        .await?;
    images::reply(&job, &answer).map_err(anyhow::Error::msg)
}

fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"message": message, "type": kind}})),
    )
        .into_response()
}
