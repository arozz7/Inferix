//! POST /v1/chat/completions — OpenAI Chat Completions API.
//!
//! Checks whether the loaded model can serve the request, then forwards it to
//! llama-server. See [`crate::server::openai_request`] and
//! [`crate::server::openai_reply`].

use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::model::registry::ModelRegistry;
use crate::server::error::ApiError;
use crate::server::openai_reply::respond;
use crate::server::openai_request::ChatRequest;
use crate::server::tracking::{RequestInfo, RequestTracker};
use crate::server::upstream::HttpUpstream;
use crate::server::AppState;

/// `POST /v1/chat/completions`
pub async fn chat_completions(
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Result<Response, ApiError> {
    // Gate: return 503 while a model switch is in progress.
    if state.switching.load(Ordering::SeqCst) {
        return Ok(switching_503());
    }

    let request = match ChatRequest::parse(&body) {
        Ok(request) => request,
        Err(message) => {
            tracing::warn!(error = %message, "rejected chat request");
            return Ok(invalid_request(message));
        }
    };

    // If the client requested a specific model that differs from the loaded one,
    // trigger a switch and return 503 so the client retries after load.
    let current = state.current_model_name().await;
    if !ModelRegistry::matches_current(request.model(), &current)
        && state.trigger_model_switch(request.model()).await
    {
        return Ok(switching_503());
    }
    // resolve returned None (unknown model) — fall through and serve with current model

    state.touch_last_request();

    let proc = state.process_snapshot().await;
    let cfg = state.config_snapshot().await;
    let model_name = model_name_from_config(&cfg);

    let request = request.into_upstream(&cfg.backend);
    let info = RequestInfo {
        id: new_id("chatcmpl"),
        model: model_name,
        protocol: "openai",
        stream: request.stream,
        messages: request.log_messages(),
    };

    tracing::info!(
        id = %info.id,
        model = %info.model,
        stream = info.stream,
        messages = info.messages.len(),
        tools = request.body["tools"].as_array().map_or(0, Vec::len),
        max_tokens = %request.body["max_tokens"],
        "OpenAI chat request"
    );

    let tracker = RequestTracker::start(state.metrics.clone(), state.conv_logger.clone(), info);
    let upstream = HttpUpstream::new(proc.http_client().clone(), &proc.base_url());
    respond(&upstream, request, tracker).await
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn invalid_request(message: String) -> Response {
    let body = serde_json::json!({
        "error": {"message": message, "type": "invalid_request_error"}
    });
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}

fn switching_503() -> Response {
    let body = serde_json::json!({
        "error": {
            "message": "model switching in progress — retry in a few seconds",
            "type": "service_unavailable",
        }
    });
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [("Retry-After", "10")],
        Json(body),
    )
        .into_response()
}

fn model_name_from_config(config: &crate::config::AppConfig) -> String {
    config
        .model
        .model_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("local-model")
        .to_string()
}

fn new_id(prefix: &str) -> String {
    format!("{}-{}", prefix, uuid::Uuid::new_v4())
}
