//! Passes a llama-server reply on to the client, streamed or not.
//!
//! What differs between the two APIs is described by a [`ReplyFormat`].

use std::convert::Infallible;

use axum::body::Bytes;
use axum::http::{header, StatusCode};
use axum::response::sse::{Event, KeepAlive};
use axum::response::{IntoResponse, Response};
use futures::stream::BoxStream;
use futures::StreamExt;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::server::error::ApiError;
use crate::server::reply_summary::ReplySummary;
use crate::server::sse::sse_response;
use crate::server::sse_decoder::SseDecoder;
use crate::server::tracking::{RequestInfo, RequestTracker};
use crate::server::upstream::{Upstream, UpstreamReply};

type Events = mpsc::Sender<Result<Event, Infallible>>;

/// What to do after reading one message of a stream.
pub enum Step {
    /// Pass these on, if any, and keep reading.
    Forward(Vec<Event>),
    /// The backend reported an error: pass it on and stop.
    Failed { event: Event, error: String },
    /// The backend has finished.
    End,
}

/// How one API's replies are read and rewritten.
pub trait ReplyFormat: Send + Sync + 'static {
    /// Sent as soon as a stream starts. llama-server sends nothing until it has
    /// read the prompt, which can take minutes, and some clients give up if
    /// nothing arrives.
    fn opening(&self, info: &RequestInfo) -> Event;

    /// Read one message of a stream and add it to `summary`.
    fn stream_message(
        &mut self,
        message: Value,
        info: &RequestInfo,
        summary: &mut ReplySummary,
    ) -> Step;

    /// Sent while a stream is quiet. By default, a comment every 15 seconds.
    fn keep_alive(&self) -> KeepAlive {
        KeepAlive::default()
    }

    /// Sent after a complete stream.
    fn closing(&self) -> Event;

    /// Tells the client why a stream ended early.
    fn failure(&self, error: &str) -> Event;

    /// Rewrite a reply that arrived in one body, and summarise it.
    fn completion(&self, body: &mut Value, info: &RequestInfo) -> ReplySummary;

    /// A backend error body, in the shape this API's clients expect.
    fn error_body(&self, body: Vec<u8>) -> Vec<u8> {
        body
    }
}

/// Send `body` to the backend and build the client's response.
pub async fn relay<F: ReplyFormat>(
    upstream: &dyn Upstream,
    body: Value,
    stream: bool,
    format: F,
    tracker: RequestTracker,
) -> Result<Response, ApiError> {
    let reply = match upstream.chat(body).await {
        Ok(reply) => reply,
        Err(error) => {
            tracker.fail(&error.to_string());
            return Err(error.into());
        }
    };
    if !reply.status.is_success() {
        return Ok(pass_through_error(reply, &format, tracker).await);
    }
    if stream {
        let (tx, rx) = mpsc::channel(256);
        let keep_alive = format.keep_alive();
        tokio::spawn(forward(reply.body, format, tracker, tx));
        Ok(sse_response(ReceiverStream::new(rx), keep_alive))
    } else {
        complete(reply, &format, tracker).await
    }
}

/// Give the client the backend's own error, with its status, so that it can
/// tell, for example, that its prompt is too long.
async fn pass_through_error<F: ReplyFormat>(
    reply: UpstreamReply,
    format: &F,
    tracker: RequestTracker,
) -> Response {
    let status = reply.status;
    let body = reply.into_bytes().await.unwrap_or_default();
    tracker.fail(&format!(
        "llama-server returned {status}: {}",
        String::from_utf8_lossy(&body)
    ));
    json_response(status, format.error_body(body))
}

async fn complete<F: ReplyFormat>(
    reply: UpstreamReply,
    format: &F,
    tracker: RequestTracker,
) -> Result<Response, ApiError> {
    let status = reply.status;
    let bytes = match reply.into_bytes().await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracker.fail(&error);
            return Err(anyhow::anyhow!("failed to read upstream body: {error}").into());
        }
    };
    let Ok(mut body) = serde_json::from_slice::<Value>(&bytes) else {
        tracker.fail("the backend's reply is not JSON");
        return Ok(json_response(status, bytes));
    };
    let summary = format.completion(&mut body, tracker.info());
    tracker.complete(&summary).await;
    Ok(json_response(status, body.to_string().into_bytes()))
}

/// Copy the backend's stream to the client until it ends or the client leaves.
async fn forward<F: ReplyFormat>(
    mut body: BoxStream<'static, Result<Bytes, String>>,
    mut format: F,
    mut tracker: RequestTracker,
    tx: Events,
) {
    if !send(&tx, format.opening(tracker.info())).await {
        return;
    }
    let mut decoder = SseDecoder::default();
    let mut summary = ReplySummary::default();
    'read: while let Some(piece) = body.next().await {
        let piece = match piece {
            Ok(piece) => piece,
            Err(error) => return interrupt(&format, tracker, &tx, &error).await,
        };
        for data in decoder.push(&piece) {
            if data == "[DONE]" {
                break 'read;
            }
            let Ok(message) = serde_json::from_str::<Value>(&data) else {
                tracing::warn!("skipped a stream line that is not JSON");
                continue;
            };
            let step = format.stream_message(message, tracker.info(), &mut summary);
            if summary.has_output() {
                tracker.saw_output();
            }
            match step {
                Step::Forward(events) => {
                    for event in events {
                        if !send(&tx, event).await {
                            return;
                        }
                    }
                }
                Step::Failed { event, error } => {
                    tracker.fail(&error);
                    send(&tx, event).await;
                    return;
                }
                Step::End => break 'read,
            }
        }
    }
    if summary.finish_reason.is_none() {
        let error = "the model server ended the reply early";
        return interrupt(&format, tracker, &tx, error).await;
    }
    tracker.complete(&summary).await;
    send(&tx, format.closing()).await;
}

/// End a stream that cannot be completed, telling the client why.
async fn interrupt<F: ReplyFormat>(format: &F, tracker: RequestTracker, tx: &Events, error: &str) {
    tracker.fail(error);
    send(tx, format.failure(error)).await;
}

/// Returns `false` when the client has gone away.
async fn send(tx: &Events, event: Event) -> bool {
    tx.send(Ok(event)).await.is_ok()
}

fn json_response(status: StatusCode, body: Vec<u8>) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}
