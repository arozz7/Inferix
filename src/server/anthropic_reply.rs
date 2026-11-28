//! Passes llama-server's Anthropic replies to the client.
//!
//! The reply keeps llama-server's content. Its `id` and `model` are replaced
//! (the latter holds a file path), and the places where it differs from the
//! Anthropic API are corrected.

use std::collections::BTreeMap;
use std::time::Duration;

use axum::response::sse::{Event, KeepAlive};
use axum::response::Response;
use serde_json::{json, Value};

use crate::server::anthropic_request::PreparedMessages;
use crate::server::error::ApiError;
use crate::server::relay::{relay, ReplyFormat, Step};
use crate::server::reply_summary::ReplySummary;
use crate::server::tracking::{RequestInfo, RequestTracker};
use crate::server::upstream::Upstream;

/// How often a quiet stream gets a `ping`.
const PING_EVERY: Duration = Duration::from_secs(5);

/// Send `request` to the backend and build the client's response.
pub async fn respond(
    upstream: &dyn Upstream,
    request: PreparedMessages,
    tracker: RequestTracker,
) -> Result<Response, ApiError> {
    let format = AnthropicReply::default();
    relay(upstream, request.body, request.stream, format, tracker).await
}

/// An error in the shape Anthropic clients read.
pub fn error_json(kind: &str, message: &str) -> Value {
    json!({"type": "error", "error": {"type": kind, "message": message}})
}

#[derive(Default)]
struct AnthropicReply {
    blocks: OpenBlocks,
}

impl ReplyFormat for AnthropicReply {
    fn opening(&self, _info: &RequestInfo) -> Event {
        ping()
    }

    /// The Anthropic API sends `ping` events during pauses, and clients such as
    /// Claude Code count on them.
    fn keep_alive(&self) -> KeepAlive {
        KeepAlive::new().interval(PING_EVERY).event(ping())
    }

    fn stream_message(
        &mut self,
        mut message: Value,
        info: &RequestInfo,
        summary: &mut ReplySummary,
    ) -> Step {
        if message["type"] == "error" || message["error"].is_object() {
            let error = from_backend_error(&message);
            return Step::Failed {
                error: error["error"].to_string(),
                event: event(&error),
            };
        }
        if message["type"] == "message_stop" {
            return Step::End;
        }
        summary.add_anthropic_event(&message);
        correct_event(&mut message, info);
        let messages = self.blocks.in_order(message);
        Step::Forward(messages.iter().map(event).collect())
    }

    fn closing(&self) -> Event {
        event(&json!({"type": "message_stop"}))
    }

    fn failure(&self, error: &str) -> Event {
        event(&error_json("api_error", error))
    }

    fn completion(&self, body: &mut Value, info: &RequestInfo) -> ReplySummary {
        identify(body, info);
        name_stop_sequence(body);
        ReplySummary::from_anthropic_message(body)
    }

    fn error_body(&self, body: Vec<u8>) -> Vec<u8> {
        let error = match serde_json::from_slice::<Value>(&body) {
            Ok(parsed) => from_backend_error(&parsed),
            Err(_) => error_json("api_error", &String::from_utf8_lossy(&body)),
        };
        error.to_string().into_bytes()
    }
}

fn ping() -> Event {
    event(&json!({"type": "ping"}))
}

/// A server-sent event named after the message's type.
fn event(message: &Value) -> Event {
    Event::default()
        .event(message["type"].as_str().unwrap_or("message"))
        .data(message.to_string())
}

/// llama-server reports errors in the OpenAI shape.
fn from_backend_error(body: &Value) -> Value {
    let error = &body["error"];
    error_json(
        error["type"].as_str().unwrap_or("api_error"),
        error["message"]
            .as_str()
            .unwrap_or("the model server reported an error"),
    )
}

/// Correct what a single stream event says.
fn correct_event(message: &mut Value, info: &RequestInfo) {
    if let Some(started) = message.get_mut("message") {
        identify(started, info);
    }
    if let Some(delta) = message.get_mut("delta") {
        name_stop_sequence(delta);
    }
    if let Some(block) = message.get_mut("content_block") {
        // Clients expect a tool call to start with empty input.
        if let (true, Some(block)) = (block["type"] == "tool_use", block.as_object_mut()) {
            block.entry("input").or_insert_with(|| json!({}));
        }
    }
}

fn identify(message: &mut Value, info: &RequestInfo) {
    if let Some(message) = message.as_object_mut() {
        message.insert("id".into(), json!(info.id));
        message.insert("model".into(), json!(info.model));
    }
}

/// llama-server says `end_turn` when a stop sequence ended the reply.
fn name_stop_sequence(reply: &mut Value) {
    let stopped = reply["stop_sequence"]
        .as_str()
        .is_some_and(|s| !s.is_empty());
    if stopped && reply["stop_reason"] == "end_turn" {
        reply["stop_reason"] = json!("stop_sequence");
    }
}

/// Blocks that have started and not stopped, and whether each holds thinking.
///
/// The Anthropic API finishes a block before it starts the next. llama-server
/// leaves the thinking block open while tool calls stream, so it is closed here.
#[derive(Default)]
struct OpenBlocks(BTreeMap<u64, bool>);

impl OpenBlocks {
    /// What to send in place of `message`.
    fn in_order(&mut self, message: Value) -> Vec<Value> {
        let index = message["index"].as_u64().unwrap_or_default();
        match message["type"].as_str() {
            Some("content_block_start") => {
                let mut out = self.close_all();
                let thinking = message["content_block"]["type"] == "thinking";
                self.0.insert(index, thinking);
                out.push(message);
                out
            }
            // A stop for a block already closed here is not repeated.
            Some("content_block_stop") => match self.0.remove(&index) {
                Some(_) => vec![message],
                None => Vec::new(),
            },
            // Its signature was sent when the block was closed.
            Some("content_block_delta")
                if message["delta"]["type"] == "signature_delta"
                    && !self.0.contains_key(&index) =>
            {
                Vec::new()
            }
            _ => vec![message],
        }
    }

    fn close_all(&mut self) -> Vec<Value> {
        let mut out = Vec::new();
        for (index, thinking) in std::mem::take(&mut self.0) {
            if thinking {
                // llama-server's signatures are empty.
                out.push(json!({"type": "content_block_delta", "index": index,
                    "delta": {"type": "signature_delta", "signature": ""}}));
            }
            out.push(json!({"type": "content_block_stop", "index": index}));
        }
        out
    }
}
