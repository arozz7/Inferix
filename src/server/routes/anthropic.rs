//! POST /v1/messages — Anthropic Messages API.
//!
//! Checks whether the loaded model can serve the request, then forwards it to
//! llama-server. See [`crate::server::anthropic_request`] and
//! [`crate::server::anthropic_reply`].

use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use crate::server::adapter_request;
use crate::server::anthropic_reply::{error_json, respond};
use crate::server::anthropic_request::MessagesRequest;
use crate::server::hold::Hold;
use crate::server::routes::{model_name, retry_later};
use crate::server::tracking::{RequestInfo, RequestTracker};
use crate::server::upstream::HttpUpstream;
use crate::server::AppState;

/// `POST /v1/messages`
pub async fn create_message(State(state): State<AppState>, body: axum::body::Bytes) -> Response {
    // Gate: return 503 while a model switch is in progress.
    if state.switching.load(Ordering::SeqCst) {
        return held_503(Hold::ModelLoading);
    }

    let request = match MessagesRequest::parse(&body) {
        Ok(request) => request,
        Err(message) => {
            tracing::warn!(error = %message, "rejected messages request");
            return error(StatusCode::BAD_REQUEST, "invalid_request_error", &message);
        }
    };

    if let Some(message) = state.unavailable_message(request.model()).await {
        return error(StatusCode::NOT_FOUND, "not_found_error", &message);
    }

    // 503 while the GPU is busy with images, or when the client asks for another
    // model: the change is started and the client retries after it.
    if let Some(hold) = state.hold_for_model(request.model()).await {
        return held_503(hold);
    }

    state.touch_last_request();

    let proc = state.process_snapshot().await;
    let cfg = state.config_snapshot().await;

    let requested = request.model().to_string();
    let mut request = request.into_upstream(&cfg.backend);
    let add_on = adapter_request::for_messages(&mut request.body, &cfg.model.adapters, &requested);
    let info = RequestInfo {
        id: format!("msg_{}", uuid::Uuid::new_v4().simple()),
        model: add_on.unwrap_or_else(|| model_name(&cfg)),
        protocol: "anthropic",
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
        "Anthropic messages request"
    );

    let tracker = RequestTracker::start(state.metrics.clone(), state.conv_logger.clone(), info);
    let upstream = HttpUpstream::new(proc.http_client().clone(), &proc.base_url(), "/v1/messages");
    match respond(&upstream, request, tracker).await {
        Ok(response) => response,
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, "api_error", &e.message()),
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    (status, Json(error_json(kind, message))).into_response()
}

fn held_503(hold: Hold) -> Response {
    retry_later(hold, |hold| error_json("overloaded_error", &hold.message()))
}
