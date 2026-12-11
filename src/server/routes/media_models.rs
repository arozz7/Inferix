//! GET /v1/media/models — the media models on offer, which one holds the GPU, and GPU memory.

use axum::extract::State;
use axum::Json;
use serde_json::Value;

use crate::server::media::catalog::{build, gpu_memory};
use crate::server::AppState;

/// `GET /v1/media/models`
pub async fn list(State(state): State<AppState>) -> Json<Value> {
    let memory = gpu_memory().await;
    Json(build(
        &state.base_config.media,
        state.gpu.image_model(),
        memory,
    ))
}
