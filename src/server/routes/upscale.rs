//! POST /v1/images/upscale — a picture at two or four times its size. On the CPU the loaded
//! models stay where they are; on the GPU the job waits its turn like an image job.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::{error, read_parts};
use crate::server::media::images::Rejected;
use crate::server::media::kandinsky_process::Kandinsky;
use crate::server::media::upscale::{enlarge, prepare, Device, Model, UpscaleJob, Upscaler};
use crate::server::media::upscale_process::Esrgan;
use crate::server::media::winky_process::Winky;
use crate::server::AppState;

/// `POST /v1/images/upscale`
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
                "upscaling is not configured on this server",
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
    tracing::info!(scale = job.scale, device = ?job.device, model = ?job.model, "upscale request");

    // On its own task: a client that gives up must not leave the GPU half switched.
    match tokio::spawn(run(state, job)).await {
        Ok(Ok(reply)) => Json(reply).into_response(),
        Ok(Err(e)) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "upscale request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            &e.to_string(),
        ),
    }
}

async fn run(state: AppState, job: UpscaleJob) -> Result<Value> {
    let media = &state.base_config.media;
    let UpscaleJob {
        picture,
        scale,
        device,
        model,
        creativity,
    } = job;
    let result = match model {
        Model::Esrgan => {
            let upscaler =
                Esrgan::from_config(&media.upscale, device).context("upscaling is not set up")?;
            enlarged_on(&state, upscaler, picture, scale, device).await?
        }
        Model::Kandinsky => {
            let upscaler = Kandinsky::from_config(&media.upscale.kandinsky, creativity)
                .context("Kandinsky is not set up")?;
            enlarged_on(&state, upscaler, picture, scale, device).await?
        }
        Model::KandinskyFlash => {
            let upscaler = Kandinsky::flash(&media.upscale.kandinsky, creativity)
                .context("Kandinsky Flash is not set up")?;
            enlarged_on(&state, upscaler, picture, scale, device).await?
        }
        Model::Winky(variant) => {
            let upscaler = Winky::from_config(&media.upscale.winky, variant)
                .context("WinkyUpscaler is not set up")?;
            enlarged_on(&state, upscaler, picture, scale, device).await?
        }
    };
    Ok(picture_reply(&result))
}

/// The reply for a picture: when it was made, and the picture with its size.
pub(super) fn picture_reply(png: &[u8]) -> Value {
    let size = imagesize::blob_size(png).ok();
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    json!({
        "created": created,
        "data": [{
            "b64_json": base64::engine::general_purpose::STANDARD.encode(png),
            "width": size.as_ref().map(|s| s.width),
            "height": size.as_ref().map(|s| s.height),
        }],
    })
}

/// `picture` enlarged on `device`. On the GPU the job holds it as an image job does, which
/// keeps chat and other jobs off it.
async fn enlarged_on<U>(
    state: &AppState,
    upscaler: U,
    picture: Bytes,
    scale: u32,
    device: Device,
) -> Result<Bytes>
where
    U: Upscaler + Send + Sync + 'static,
{
    match device {
        Device::Cpu => enlarge(&upscaler, picture, scale).await,
        Device::Gpu => {
            let model = state
                .base_config
                .media
                .find(None)
                .context("no image model is set up")?;
            state
                .gpu
                .run(state, model, |_server| {
                    async move { enlarge(&upscaler, picture, scale).await }.boxed()
                })
                .await
        }
    }
}
