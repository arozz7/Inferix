//! Returns llama-server's chat reply to an OpenAI client.
//!
//! Replies are passed through, including `tool_calls` and `reasoning_content`.
//! Only the request id and model name are replaced (llama-server reports the
//! model's file path).

use std::time::{SystemTime, UNIX_EPOCH};

use axum::response::sse::Event;
use axum::response::Response;
use serde_json::{json, Value};

use crate::server::error::ApiError;
use crate::server::openai_request::PreparedRequest;
use crate::server::relay::{relay, ReplyFormat, Step};
use crate::server::reply_summary::ReplySummary;
use crate::server::tracking::{RequestInfo, RequestTracker};
use crate::server::upstream::Upstream;

/// Send `request` to the backend and build the client's response.
pub async fn respond(
    upstream: &dyn Upstream,
    request: PreparedRequest,
    tracker: RequestTracker,
) -> Result<Response, ApiError> {
    let format = OpenAiReply {
        include_usage: request.include_usage,
    };
    relay(upstream, request.body, request.stream, format, tracker).await
}

struct OpenAiReply {
    /// The client asked for the token counts at the end of a stream.
    include_usage: bool,
}

impl ReplyFormat for OpenAiReply {
    fn opening(&self, info: &RequestInfo) -> Event {
        event(&opening_chunk(info))
    }

    fn stream_message(
        &mut self,
        chunk: Value,
        info: &RequestInfo,
        summary: &mut ReplySummary,
    ) -> Step {
        if chunk["error"].is_object() {
            return Step::Failed {
                error: chunk["error"].to_string(),
                event: event(&chunk),
            };
        }
        summary.add_chunk(&chunk);
        let chunk = rewrite_chunk(chunk, info, self.include_usage);
        Step::Forward(chunk.iter().map(event).collect())
    }

    fn closing(&self) -> Event {
        Event::default().data("[DONE]")
    }

    fn failure(&self, error: &str) -> Event {
        event(&json!({"error": {"message": error, "type": "server_error"}}))
    }

    fn completion(&self, body: &mut Value, info: &RequestInfo) -> ReplySummary {
        rewrite_completion(body, info);
        ReplySummary::from_completion(body)
    }
}

fn event(message: &Value) -> Event {
    Event::default().data(message.to_string())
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
