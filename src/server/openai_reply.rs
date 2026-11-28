//! Returns llama-server's chat reply to an OpenAI client.
//!
//! Replies are passed through, including `tool_calls` and `reasoning_content`.
//! Only the request id and model name are replaced (llama-server reports the
//! model's file path).

use std::convert::Infallible;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{header, StatusCode};
use axum::response::sse::Event;
use axum::response::{IntoResponse, Response};
use futures::stream::BoxStream;
use futures::StreamExt;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::server::error::ApiError;
use crate::server::openai_request::PreparedRequest;
use crate::server::reply_summary::ReplySummary;
use crate::server::sse::sse_response;
use crate::server::sse_decoder::SseDecoder;
use crate::server::tracking::{RequestInfo, RequestTracker};
use crate::server::upstream::{Upstream, UpstreamReply};

type Events = mpsc::Sender<Result<Event, Infallible>>;

/// Send `request` to the backend and build the client's response.
pub async fn respond(
    upstream: &dyn Upstream,
    request: PreparedRequest,
    tracker: RequestTracker,
) -> Result<Response, ApiError> {
    let reply = match upstream.chat(request.body).await {
        Ok(reply) => reply,
        Err(error) => {
            tracker.fail(&error.to_string());
            return Err(error.into());
        }
    };
    if !reply.status.is_success() {
        return pass_through_error(reply, tracker).await;
    }
    if request.stream {
        Ok(streamed(reply.body, tracker, request.include_usage))
    } else {
        complete(reply, tracker).await
    }
}

/// Give the client the backend's own error, so that it can tell, for example,
/// that its prompt is too long.
async fn pass_through_error(
    reply: UpstreamReply,
    tracker: RequestTracker,
) -> Result<Response, ApiError> {
    let status = reply.status;
    let body = reply.into_bytes().await.unwrap_or_default();
    tracker.fail(&format!(
        "llama-server returned {status}: {}",
        String::from_utf8_lossy(&body)
    ));
    Ok(json_response(status, body))
}

async fn complete(reply: UpstreamReply, tracker: RequestTracker) -> Result<Response, ApiError> {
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
    rewrite_completion(&mut body, tracker.info());
    let summary = ReplySummary::from_completion(&body);
    tracker.complete(&summary).await;
    Ok(json_response(status, body.to_string().into_bytes()))
}

fn streamed(
    body: BoxStream<'static, Result<axum::body::Bytes, String>>,
    tracker: RequestTracker,
    include_usage: bool,
) -> Response {
    let (tx, rx) = mpsc::channel(256);
    tokio::spawn(forward(body, tracker, include_usage, tx));
    sse_response(ReceiverStream::new(rx))
}

/// Copy the backend's stream to the client until it ends or the client leaves.
async fn forward(
    mut body: BoxStream<'static, Result<axum::body::Bytes, String>>,
    mut tracker: RequestTracker,
    include_usage: bool,
    tx: Events,
) {
    // llama-server sends nothing until it has read the prompt, which can take
    // minutes. Some clients give up if no message arrives, so open at once.
    if !send(&tx, opening_chunk(tracker.info()).to_string()).await {
        return;
    }
    let mut decoder = SseDecoder::default();
    let mut summary = ReplySummary::default();
    'read: while let Some(piece) = body.next().await {
        let piece = match piece {
            Ok(piece) => piece,
            Err(error) => return interrupt(tracker, &tx, &error).await,
        };
        for data in decoder.push(&piece) {
            if data == "[DONE]" {
                break 'read;
            }
            let Ok(chunk) = serde_json::from_str::<Value>(&data) else {
                tracing::warn!("skipped a stream line that is not JSON");
                continue;
            };
            if chunk["error"].is_object() {
                tracker.fail(&chunk["error"].to_string());
                send(&tx, chunk.to_string()).await;
                return;
            }
            if summary.add_chunk(&chunk) {
                tracker.saw_output();
            }
            if let Some(chunk) = rewrite_chunk(chunk, tracker.info(), include_usage) {
                if !send(&tx, chunk.to_string()).await {
                    return;
                }
            }
        }
    }
    if summary.finish_reason.is_none() {
        return interrupt(tracker, &tx, "the model server ended the reply early").await;
    }
    tracker.complete(&summary).await;
    send(&tx, "[DONE]".to_string()).await;
}

/// End a stream that cannot be completed, telling the client why.
async fn interrupt(tracker: RequestTracker, tx: &Events, error: &str) {
    tracker.fail(error);
    let body = json!({"error": {"message": error, "type": "server_error"}});
    send(tx, body.to_string()).await;
}

/// Returns `false` when the client has gone away.
async fn send(tx: &Events, data: String) -> bool {
    tx.send(Ok(Event::default().data(data))).await.is_ok()
}

/// The first message of a stream, naming the speaker.
fn opening_chunk(info: &RequestInfo) -> Value {
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut chunk = json!({
        "object": "chat.completion.chunk",
        "created": created,
        "choices": [{
            "index": 0,
            "delta": {"role": "assistant", "content": ""},
            "finish_reason": null,
        }],
    });
    identify(&mut chunk, info);
    chunk
}

/// Remove the speaker's role, which [`opening_chunk`] has already sent. Returns
/// `true` if the chunk then says nothing.
fn only_repeated_the_role(chunk: &mut Value) -> bool {
    let unfinished = chunk["choices"][0]["finish_reason"].is_null();
    let Some(delta) = chunk
        .pointer_mut("/choices/0/delta")
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    delta.remove("role").is_some() && unfinished && delta.values().all(Value::is_null)
}

/// The chunk to send, or `None` if the client should not get it: a repeated
/// role, or token counts the client did not ask for.
fn rewrite_chunk(mut chunk: Value, info: &RequestInfo, include_usage: bool) -> Option<Value> {
    if only_repeated_the_role(&mut chunk) {
        return None;
    }
    if !include_usage {
        let had_usage = chunk
            .as_object_mut()
            .is_some_and(|fields| fields.remove("usage").is_some());
        let no_choices = chunk["choices"].as_array().is_some_and(Vec::is_empty);
        if had_usage && no_choices {
            return None;
        }
    }
    identify(&mut chunk, info);
    Some(chunk)
}

fn rewrite_completion(body: &mut Value, info: &RequestInfo) {
    identify(body, info);
    let Some(message) = body
        .pointer_mut("/choices/0/message")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    if message
        .get("reasoning_content")
        .is_some_and(|r| !r.is_null())
    {
        return;
    }
    // Some llama-server builds leave the reasoning inside `content`.
    let Some(content) = message.get("content").and_then(Value::as_str) else {
        return;
    };
    if !content.trim_start().starts_with("<think>") {
        return;
    }
    let (visible, reasoning) = split_reasoning(content);
    message.insert("content".into(), json!(visible));
    if let Some(reasoning) = reasoning {
        message.insert("reasoning_content".into(), json!(reasoning));
    }
}

fn identify(reply: &mut Value, info: &RequestInfo) {
    if let Some(fields) = reply.as_object_mut() {
        fields.insert("id".into(), json!(info.id));
        fields.insert("model".into(), json!(info.model));
    }
}

/// Split a `<think>...</think>` block out of a complete response. Returns
/// `(visible_content, reasoning_content)`; the second is `None` when there is no
/// block or it is empty.
fn split_reasoning(content: &str) -> (String, Option<String>) {
    if let (Some(start), Some(end)) = (content.find("<think>"), content.find("</think>")) {
        if end > start {
            let reasoning = content[start + "<think>".len()..end].trim().to_string();
            let mut visible = String::with_capacity(content.len());
            visible.push_str(&content[..start]);
            visible.push_str(&content[end + "</think>".len()..]);
            let visible = visible.trim().to_string();
            let reasoning = (!reasoning.is_empty()).then_some(reasoning);
            return (visible, reasoning);
        }
    }
    (content.to_string(), None)
}

fn json_response(status: StatusCode, body: Vec<u8>) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

#[cfg(test)]
mod tests {
    use super::split_reasoning;

    #[test]
    fn split_reasoning_extracts_think_block() {
        let (visible, reasoning) = split_reasoning("<think>pondering</think>the answer");
        assert_eq!(visible, "the answer");
        assert_eq!(reasoning.as_deref(), Some("pondering"));
    }

    #[test]
    fn split_reasoning_no_think_block_passes_through() {
        let (visible, reasoning) = split_reasoning("just an answer");
        assert_eq!(visible, "just an answer");
        assert_eq!(reasoning, None);
    }

    #[test]
    fn split_reasoning_empty_think_block_yields_no_reasoning() {
        let (visible, reasoning) = split_reasoning("<think></think>the answer");
        assert_eq!(visible, "the answer");
        assert_eq!(reasoning, None);
    }

    #[test]
    fn split_reasoning_preserves_tool_call_tags_in_visible_content() {
        let (visible, reasoning) = split_reasoning(
            "<think>need to read the file</think>\n<tool_call>\n{\"name\": \"Read\"}\n</tool_call>",
        );
        assert_eq!(reasoning.as_deref(), Some("need to read the file"));
        assert!(visible.contains("<tool_call>"));
    }
}
