//! Prepares a client's chat request for llama-server.
//!
//! The request is forwarded as received. Only values the client left out are
//! filled in, so tools, images and earlier reasoning reach the model unchanged.

use serde_json::{json, Map, Value};

use crate::config::BackendConfig;
use crate::conversation_log::LogMessage;
use crate::server::client_request::{fill, fill_sampling, parse_body, DEFAULT_MAX_TOKENS};
use crate::server::reply_summary::tool_call_log_text;

/// A request that has a model name and a list of messages.
#[derive(Debug)]
pub struct ChatRequest {
    model: String,
    body: Map<String, Value>,
}

/// A request ready to send to llama-server.
#[derive(Debug)]
pub struct PreparedRequest {
    pub body: Value,
    /// The client asked for a streamed reply.
    pub stream: bool,
    /// The client asked for the token counts at the end of a stream.
    pub include_usage: bool,
}

impl ChatRequest {
    /// Read a request body. The error is a message for the client.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let (model, body) = parse_body(bytes)?;
        Ok(Self { model, body })
    }

    /// The model the client asked for.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// Fill in what the client omitted, using the running model's settings.
    pub fn into_upstream(self, backend: &BackendConfig) -> PreparedRequest {
        let mut body = self.body;
        body.insert("model".into(), json!("local"));
        // The reasoning effort is set per model in the config. Templates reject
        // levels they do not know, so a client's value is not passed on.
        if body.remove("reasoning_effort").is_some() {
            tracing::debug!("client reasoning_effort ignored; set it in the config");
        }

        let limit = body.remove("max_completion_tokens");
        body.entry("max_tokens")
            .or_insert_with(|| limit.unwrap_or_else(|| json!(DEFAULT_MAX_TOKENS)));
        fill_sampling(&mut body, backend);
        fill(&mut body, "min_p", backend.min_p.map(|v| json!(v)));

        let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
        let include_usage = body
            .get("stream_options")
            .and_then(|options| options["include_usage"].as_bool())
            .unwrap_or(false);
        if stream {
            // Always ask for token counts: metrics need them.
            body.insert("stream_options".into(), json!({"include_usage": true}));
        }

        PreparedRequest {
            body: Value::Object(body),
            stream,
            include_usage,
        }
    }
}

impl PreparedRequest {
    /// The messages as text, for the conversation log.
    pub fn log_messages(&self) -> Vec<LogMessage> {
        let messages = self.body["messages"].as_array().into_iter().flatten();
        messages
            .map(|message| LogMessage {
                role: message["role"].as_str().unwrap_or_default().to_string(),
                content: log_content(message),
            })
            .collect()
    }
}

/// A message's text, with other parts named (images are not logged) and any
/// tool calls added.
fn log_content(message: &Value) -> String {
    let mut text = match &message["content"] {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|part| match part["text"].as_str() {
                Some(text) => text.to_string(),
                None => format!("[{}]", part["type"].as_str().unwrap_or("part")),
            })
            .collect(),
        Value::Null => String::new(),
        other => other.to_string(),
    };
    if let Some(calls) = message["tool_calls"].as_array() {
        for call in calls {
            if !text.is_empty() {
                text.push('\n');
            }
            let function = &call["function"];
            text.push_str(&tool_call_log_text(
                function["name"].as_str().unwrap_or_default(),
                function["arguments"].as_str().unwrap_or_default(),
            ));
        }
    }
    text
}
