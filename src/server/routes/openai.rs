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
use serde_json::json;

use crate::server::adapter_request;
use crate::server::error::ApiError;
use crate::server::hold::Hold;
use crate::server::openai_reply::respond;
use crate::server::openai_request::ChatRequest;
use crate::server::routes::{model_name, retry_later};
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
        return Ok(held_503(Hold::ModelLoading));
    }

    let request = match ChatRequest::parse(&body) {
        Ok(request) => request,
        Err(message) => {
            tracing::warn!(error = %message, "rejected chat request");
            return Ok(invalid_request(message));
        }
    };

    if let Some(message) = state.unavailable_message(request.model()).await {
        return Ok(model_unavailable(message));
    }

    // 503 while the GPU is busy with images, or when the client asks for another
    // model: the change is started and the client retries after it.
    if let Some(hold) = state.hold_for_model(request.model()).await {
        return Ok(held_503(hold));
    }

    state.touch_last_request();

    let proc = state.process_snapshot().await;
    let cfg = state.config_snapshot().await;
    let requested = request.model().to_string();
    let mut request = request.into_upstream(&cfg.backend);
    let add_on = adapter_request::for_chat(&mut request.body, &cfg.model.adapters, &requested);
    let model_name = add_on.unwrap_or_else(|| model_name(&cfg));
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
    let upstream = HttpUpstream::new(
        proc.http_client().clone(),
        &proc.base_url(),
        "/v1/chat/completions",
    );
    respond(&upstream, request, tracker).await
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn invalid_request(message: String) -> Response {
    let body = serde_json::json!({
        "error": {"message": message, "type": "invalid_request_error"}
    });
    (StatusCode::BAD_REQUEST, Json(body)).into_response()
}

fn model_unavailable(message: String) -> Response {
    let body = json!({
        "error": {"message": message, "type": "invalid_request_error", "code": "model_unavailable"}
    });
    (StatusCode::NOT_FOUND, Json(body)).into_response()
}

fn held_503(hold: Hold) -> Response {
    retry_later(hold, |hold| {
        json!({"error": {
            "message": hold.message(),
            "type": "service_unavailable",
            "code": hold.code(),
            "retry_after_seconds": hold.retry_after_secs(),
        }})
    })
}

fn new_id(prefix: &str) -> String {
    format!("{}-{}", prefix, uuid::Uuid::new_v4())
}
