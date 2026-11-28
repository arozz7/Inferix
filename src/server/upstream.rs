//! The backend that answers chat requests, behind a trait so that routes can be
//! tested without a model.

use anyhow::Context;
use axum::body::Bytes;
use axum::http::StatusCode;
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::StreamExt;
use serde_json::Value;

/// A backend's answer: its status and its body as it arrives.
pub struct UpstreamReply {
    pub status: StatusCode,
    /// Pieces of the body; an error ends the reply.
    pub body: BoxStream<'static, Result<Bytes, String>>,
}

impl UpstreamReply {
    /// Read the whole body.
    pub async fn into_bytes(mut self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        while let Some(piece) = self.body.next().await {
            bytes.extend_from_slice(&piece?);
        }
        Ok(bytes)
    }
}

/// Something that answers chat requests, in the format of the endpoint it was
/// built for.
pub trait Upstream: Send + Sync {
    /// Send `body` to the chat endpoint.
    fn chat(&self, body: Value) -> BoxFuture<'_, anyhow::Result<UpstreamReply>>;
}

/// The running llama-server.
pub struct HttpUpstream {
    client: reqwest::Client,
    url: String,
}

impl HttpUpstream {
    /// `base_url` is the server's address; `path` is the endpoint on it.
    pub fn new(client: reqwest::Client, base_url: &str, path: &str) -> Self {
        Self {
            client,
            url: format!("{base_url}{path}"),
        }
    }
}

impl Upstream for HttpUpstream {
    fn chat(&self, body: Value) -> BoxFuture<'_, anyhow::Result<UpstreamReply>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.url)
                .json(&body)
                .send()
                .await
                .with_context(|| format!("upstream request to {} failed", self.url))?;
            let status =
                StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let body = response
                .bytes_stream()
                .map(|piece| piece.map_err(|e| e.to_string()))
                .boxed();
            Ok(UpstreamReply { status, body })
        })
    }
}
