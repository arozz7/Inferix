//! POST /v1/images/segment: select things in a picture by name, box or click, with SAM 3. The
//! worker takes the GPU like an image model and keeps its model loaded until chat needs the GPU
//! back, so a run of requests pays the loading once. It only makes masks, never pixels.

use std::time::Duration;

use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::{header, HeaderName, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use futures::FutureExt;
use serde_json::{json, Value};

use super::images::{error, read_parts};
use crate::config::SEGMENT_MODEL;
use crate::server::media::media_process::segment_holder;
use crate::server::media::segment::{
    bbox_of, choose, edit_mask_png, grow, matte_png, parse_request, read_answer, worker_body,
    Found, Output, Prompt, SegmentRequest,
};
use crate::server::AppState;

/// The licence of SAM 3, repeated in every answer as the other media endpoints do.
const LICENSE: &str = "SAM License";
const COMMERCIAL_USE: &str = "yes, not for military, weapons or other uses it prohibits";

/// `POST /v1/images/segment`
pub async fn create(
    State(state): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    if !state.base_config.media.segment.is_configured() {
        return error(
            StatusCode::NOT_FOUND,
            "invalid_request_error",
            "segmentation is not configured on this server",
        );
    }
    let request = match read_parts(form).await.and_then(parse_request) {
        Ok(request) => request,
        Err(message) => return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message),
    };
    tracing::info!(
        width = request.width,
        height = request.height,
        output = ?request.output,
        "segment request"
    );
    // On its own task: a client that gives up must not leave the GPU half switched.
    match tokio::spawn(run(state, request)).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(e)) => {
            let message = format!("{e:#}");
            tracing::error!(error = %message, "segment request failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &message)
        }
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "api_error",
            &e.to_string(),
        ),
    }
}

async fn run(state: AppState, request: SegmentRequest) -> anyhow::Result<Response> {
    let config = &state.base_config.media.segment;
    let timeout = Duration::from_secs(config.request_timeout_secs);
    let body = worker_body(&request, config.max_instances, config.threshold);
    let answer = state
        .gpu
        .run(&state, &segment_holder(), |process| {
            async move { process.segmenter()?.segment(&body, timeout).await }.boxed()
        })
        .await?;
    let found = read_answer(&answer, request.width, request.height)?;
    reply(&request, &found)
}

/// The answer for the client: the PNG they asked for, or all candidates as JSON.
fn reply(request: &SegmentRequest, found: &[Found]) -> anyhow::Result<Response> {
    if request.output == Output::Json {
        return Ok(Json(candidates(request, found)?).into_response());
    }
    let mask = match choose(found, &request.prompt, request.candidate) {
        Ok(mask) => grow(&mask, request.grow),
        Err(message) => {
            return Ok(error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request_error",
                &message,
            ))
        }
    };
    let png = match request.output {
        Output::Matte => matte_png(&mask)?,
        _ => edit_mask_png(&mask)?,
    };
    Ok((
        [
            (header::CONTENT_TYPE, "image/png".to_string()),
            (
                HeaderName::from_static("x-model"),
                SEGMENT_MODEL.to_string(),
            ),
            (HeaderName::from_static("x-license"), LICENSE.to_string()),
            (
                HeaderName::from_static("x-instances"),
                found.len().to_string(),
            ),
        ],
        png,
    )
        .into_response())
}

/// Every instance or candidate, best first, with its score, box and matte.
fn candidates(request: &SegmentRequest, found: &[Found]) -> anyhow::Result<Value> {
    let mut list = Vec::new();
    for (index, item) in found.iter().enumerate() {
        let mask = grow(&item.mask, request.grow);
        let png = matte_png(&mask)?;
        let area = mask.pixels().filter(|p| p[0] > 127).count() as f64
            / (f64::from(request.width) * f64::from(request.height));
        list.push(json!({
            "index": index,
            "score": item.score,
            "bbox": bbox_of(&mask).unwrap_or(item.bbox),
            "area": area,
            "matte": base64::engine::general_purpose::STANDARD.encode(&png),
        }));
    }
    let prompt = match &request.prompt {
        Prompt::Name(_) => "name",
        Prompt::Box(_) => "box",
        Prompt::Points(_) => "point",
    };
    Ok(json!({
        "object": "image.segmentation",
        "model": SEGMENT_MODEL,
        "license": LICENSE,
        "commercial_use": COMMERCIAL_USE,
        "prompt": prompt,
        "width": request.width,
        "height": request.height,
        "grow": request.grow,
        "candidates": list,
    }))
}
