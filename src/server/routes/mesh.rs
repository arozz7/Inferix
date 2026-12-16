//! POST /v1/3d/generations — a textured `.glb` of the object in a picture. The job waits
//! its turn for the GPU like an image job.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::{error, read_parts};
use crate::server::media::cutout_process::Rembg;
use crate::server::media::images::Rejected;
use crate::server::media::mesh::{object, prepare, MeshJob};
use crate::server::media::mesh_process::TripoSr;
use crate::server::AppState;

/// `POST /v1/3d/generations`
pub async fn create(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let parts = match read_parts(form).await {
        Ok(parts) => parts,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    let config = Arc::clone(&state.base_config);
    let checked = tokio::task::spawn_blocking(move || prepare(parts, &config.media)).await;
    let job = match checked {
        Ok(Ok(job)) => job,
        Ok(Err(Rejected::NotConfigured)) => {
            return error(
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "3D generation is not configured on this server",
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
    tracing::info!(options = ?job.options, "3D request");

    // On its own task: a client that gives up must not leave the GPU half switched.
    match tokio::spawn(run(state, job)).await {
        Ok(Ok(reply)) => Json(reply).into_response(),
        Ok(Err(e)) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "3D request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            &e.to_string(),
        ),
    }
}

async fn run(state: AppState, job: MeshJob) -> Result<Value> {
    let media = &state.base_config.media;
    let generator = TripoSr::from_config(&media.mesh).context("3D generation is not set up")?;
    let cutter = Rembg::from_config(&media.background);
    let picture = object(cutter.as_ref(), job.picture, job.cut_out)
        .await
        .context("the background could not be removed")?;
    let options = job.options;
    // Holding the GPU as an image job does keeps chat and other jobs off it.
    let model = media.find(None).context("no image model is set up")?;
    let glb = state
        .gpu
        .run(&state, model, |_server| {
            async move { generator.make(picture, &options).await }.boxed()
        })
        .await?;
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    Ok(json!({
        "created": created,
        "data": [{
            "b64_json": base64::engine::general_purpose::STANDARD.encode(&glb),
            "format": "glb",
        }],
    }))
}
