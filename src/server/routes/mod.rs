pub mod admin;
pub mod anthropic;
pub mod background;
pub mod capabilities;
pub mod images;
pub mod media_models;
pub mod mesh;
pub mod metrics;
pub mod models;
pub mod music;
mod music_upload;
pub mod notes;
pub mod openai;
pub mod profiles;
pub mod reflection;
pub mod segment;
pub mod sfx;
pub mod similarity;
pub mod speech;
pub mod stems;
pub mod upscale;
pub mod video;
pub mod video_upscale;
pub mod voice_design;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::Value;

use crate::config::AppConfig;

/// Sent while the model is being changed.
const SWITCHING_MESSAGE: &str = "model switching in progress — retry in a few seconds";

/// A 503 telling the client to try again shortly. Each API supplies its own
/// error body.
fn retry_later(body: Value) -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [("Retry-After", "10")],
        Json(body),
    )
        .into_response()
}

/// The loaded model's short name: its file name without the extension.
fn model_name(config: &AppConfig) -> String {
    config
        .model
        .model_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("local-model")
        .to_string()
}
