//! A mock backend and helpers for tests of the reply paths.

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::response::Response;
use futures::future::BoxFuture;
use futures::StreamExt;
use serde_json::Value;

use super::sse_decoder::SseDecoder;
use super::tracking::{RequestInfo, RequestTracker};
use super::upstream::{Upstream, UpstreamReply};
use crate::conversation_log::ConversationLogger;
use crate::metrics::MetricsCollector;

/// A backend that answers with recorded bytes.
pub struct MockUpstream {
    pub status: StatusCode,
    pub pieces: Vec<Result<Vec<u8>, String>>,
    /// The body of the last request received.
    pub sent: Mutex<Option<Value>>,
}

impl MockUpstream {
    pub fn ok(body: &str) -> Self {
        Self {
            status: StatusCode::OK,
            // Small pieces, so that lines are split between them.
            pieces: body.as_bytes().chunks(37).map(|c| Ok(c.to_vec())).collect(),
            sent: Mutex::new(None),
        }
    }
}

impl Upstream for MockUpstream {
    fn chat(&self, body: Value) -> BoxFuture<'_, anyhow::Result<UpstreamReply>> {
        *self.sent.lock().unwrap() = Some(body);
        let pieces = self.pieces.clone().into_iter();
        let reply = UpstreamReply {
            status: self.status,
            body: futures::stream::iter(pieces.map(|p| p.map(Into::into))).boxed(),
        };
        Box::pin(async move { Ok(reply) })
    }
}

/// A backend that accepts the request and then says nothing, as llama-server
/// does while it reads a long prompt.
pub struct SilentUpstream;

impl Upstream for SilentUpstream {
    fn chat(&self, _body: Value) -> BoxFuture<'_, anyhow::Result<UpstreamReply>> {
        let reply = UpstreamReply {
            status: StatusCode::OK,
            body: futures::stream::pending().boxed(),
        };
        Box::pin(async move { Ok(reply) })
    }
}

/// Fresh metrics and a tracker that records into them.
pub fn tracker(
    id: &str,
    protocol: &'static str,
    stream: bool,
) -> (Arc<MetricsCollector>, RequestTracker) {
    let metrics = MetricsCollector::start();
    let tracker = RequestTracker::start(
        Arc::clone(&metrics),
        Arc::new(ConversationLogger::new("unused".into(), false).unwrap()),
        RequestInfo {
            id: id.into(),
            model: "friendly-name".into(),
            protocol,
            stream,
            messages: Vec::new(),
        },
    );
    (metrics, tracker)
}

/// The whole response body.
pub async fn text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// The first piece of a response that may never end.
pub async fn first_piece(response: Response) -> String {
    let mut body = response.into_body().into_data_stream();
    let piece = tokio::time::timeout(std::time::Duration::from_secs(5), body.next())
        .await
        .expect("nothing was sent")
        .unwrap()
        .unwrap();
    String::from_utf8(piece.to_vec()).unwrap()
}

/// The `data:` payloads of a server-sent event stream.
pub fn data_lines(stream: &str) -> Vec<String> {
    SseDecoder::default().push(stream.as_bytes())
}

/// The payloads that are JSON.
pub fn json_messages(stream: &str) -> Vec<Value> {
    data_lines(stream)
        .iter()
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect()
}
