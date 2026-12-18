//! POST /v1/images/reflection-removal — a photograph without the reflections in glass. The
//! job takes the GPU as an image job does, and chat waits.

use std::sync::Arc;

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::Value;

use super::images::{error, read_parts};
use super::upscale::picture_reply;
use crate::server::media::images::Rejected;
use crate::server::media::reflection::prepare;
use crate::server::media::reflection_process::WindowSeat;
use crate::server::AppState;

/// `POST /v1/images/reflection-removal`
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
    let checked = tokio::task::spawn_blocking(move || prepare(parts, &config.media)).await;
    let picture = match checked {
        Ok(Ok(picture)) => picture,
        Ok(Err(Rejected::NotConfigured)) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "reflection removal is not configured on this server",
            )
        }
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
    tracing::info!(bytes = picture.len(), "reflection removal request");

    // On its own task: a client that gives up must not leave the GPU half switched.
    match tokio::spawn(run(state, picture)).await {
        Ok(Ok(reply)) => Json(reply).into_response(),
        Ok(Err(e)) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "reflection removal request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            &e.to_string(),
        ),
    }
}

async fn run(state: AppState, picture: Bytes) -> Result<Value> {
    let media = &state.base_config.media;
    let windowseat =
        WindowSeat::from_config(&media.reflection).context("reflection removal is not set up")?;
    // Holding the GPU as an image job does keeps chat and other jobs off it.
    let model = media.find(None).context("no image model is set up")?;
    let result = state
        .gpu
        .run(&state, model, |_server| {
            async move { windowseat.remove(picture).await }.boxed()
        })
        .await?;
    Ok(picture_reply(&result))
}
