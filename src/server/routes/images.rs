//! POST /v1/images/generations and /v1/images/edits — images from `sd-server`, which
//! takes the GPU for the job.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use axum::body::Bytes;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures::FutureExt;
use serde_json::{json, Value};

use crate::server::media::cutout::cut_reply;
use crate::server::media::cutout_process::Rembg;
use crate::server::media::edits::prepare_edit;
use crate::server::media::images::{self, ImageJob, Rejected};
use crate::server::media::masks::paste_reply;
use crate::server::AppState;

/// `POST /v1/images/generations`
pub async fn generations(State(state): State<AppState>, body: Bytes) -> Response {
    let job = images::prepare(&body, &state.base_config.media, random_seed());
    answer(state, job).await
}

/// `POST /v1/images/edits`
pub async fn edits(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let parts = match read_parts(form).await {
        Ok(parts) => parts,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    // Turning a large photograph upright takes a while.
    let config = Arc::clone(&state.base_config);
    let seed = random_seed();
    match tokio::task::spawn_blocking(move || prepare_edit(parts, &config.media, seed)).await {
        Ok(job) => answer(state, job).await,
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            &e.to_string(),
        ),
    }
}

/// Every part of the form: its field name and content.
pub(super) async fn read_parts(
    form: Result<Multipart, MultipartRejection>,
) -> Result<Vec<(String, Bytes)>, String> {
    let unreadable = |e: &dyn std::fmt::Display| format!("invalid multipart request: {e}");
    let mut form = form.map_err(|e| unreadable(&e))?;
    let mut parts = Vec::new();
    while let Some(field) = form.next_field().await.map_err(|e| unreadable(&e))? {
        let name = field.name().unwrap_or_default().to_string();
        let content = field.bytes().await.map_err(|e| unreadable(&e))?;
        parts.push((name, content));
    }
    Ok(parts)
}

pub(super) fn random_seed() -> i64 {
    (uuid::Uuid::new_v4().as_u128() % i32::MAX as u128) as i64
}

async fn answer(state: AppState, job: Result<ImageJob, Rejected>) -> Response {
    let job = match job {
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
        pictures = job.images.len(),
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

pub(super) async fn run(state: AppState, job: ImageJob) -> anyhow::Result<Value> {
    let timeout = Duration::from_secs(state.base_config.media.request_timeout_secs);
    let body = job.body.clone();
    let images = job.images.clone();
    let from_picture = job.from_picture;
    let tileable = job.tileable;
    let answer = state
        .gpu
        .run(&state, &job.model, |process| {
            async move {
                let process = process.image()?;
                if tileable {
                    process.generate_tileable(&body, timeout).await
                } else if from_picture {
                    process.edit_from_picture(&body, timeout).await
                } else if images.is_empty() {
                    process.generate(&body, timeout).await
                } else {
                    process.edit(&body, images, timeout).await
                }
            }
            .boxed()
        })
        .await?;
    let mut reply = images::reply(&job, &answer).map_err(anyhow::Error::msg)?;
    if job.transparent {
        let cutter = Rembg::from_config(&state.base_config.media.background)
            .context("background removal is not set up")?;
        cut_reply(&cutter, &mut reply)
            .await
            .context("the picture was made, but its background could not be removed")?;
    }
    // Last, so that outside the mask nothing at all has touched the picture.
    if let Some(paste) = job.paste {
        reply =
            tokio::task::spawn_blocking(move || paste_reply(&paste, &mut reply).map(|()| reply))
                .await??;
    }
    Ok(reply)
}

pub(super) fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    (
        status,
        Json(json!({"error": {"message": message, "type": kind}})),
    )
        .into_response()
}
