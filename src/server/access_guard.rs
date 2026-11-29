//! Applies [`super::access`] to every request.

use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::ORIGIN;
use axum::http::StatusCode;
use axum::middleware::{from_fn_with_state, Next};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::json;
use tokio::net::TcpListener;

use super::access::{AccessPolicy, Refusal};
use super::anthropic_reply::error_json;

/// Path of the Anthropic API, which has its own error shape.
const ANTHROPIC_PATH: &str = "/v1/messages";

/// Check every request to `router`, unknown paths included.
pub fn guard(router: Router, policy: AccessPolicy) -> Router {
    router.layer(from_fn_with_state(Arc::new(policy), check_access))
}

/// Serve `router` until `shutdown` completes, telling [`guard`] who connects.
/// Without that, every request counts as coming from another device.
pub async fn serve_with_peers(
    listener: TcpListener,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service)
        .with_graceful_shutdown(shutdown)
        .await
}

async fn check_access(
    State(policy): State<Arc<AccessPolicy>>,
    request: Request,
    next: Next,
) -> Response {
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    match policy.check(peer, request.headers()) {
        Ok(()) => next.run(request).await,
        Err(refusal) => {
            let path = request.uri().path();
            tracing::warn!(
                peer = ?peer,
                path,
                origin = ?request.headers().get(ORIGIN),
                reason = %refusal,
                "request refused"
            );
            refusal_response(path, refusal)
        }
    }
}

fn refusal_response(path: &str, refusal: Refusal) -> Response {
    let (status, kind) = match refusal {
        Refusal::ForeignOrigin | Refusal::NoKeyConfigured => {
            (StatusCode::FORBIDDEN, "permission_error")
        }
        Refusal::WrongKey => (StatusCode::UNAUTHORIZED, "authentication_error"),
    };
    let message = refusal.to_string();
    let body = if path == ANTHROPIC_PATH {
        error_json(kind, &message)
    } else {
        json!({"error": {"message": message, "type": kind}})
    };
    (status, Json(body)).into_response()
}
