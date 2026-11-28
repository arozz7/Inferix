//! Prepares a client's Anthropic request for llama-server's `/v1/messages`.
//!
//! Content, tools and earlier thinking are forwarded as received. The changes
//! made here fill omitted values or cover what llama-server does differently.

use serde_json::{json, Map, Value};

use crate::config::BackendConfig;
use crate::conversation_log::LogMessage;
use crate::server::client_request::{fill, fill_sampling, parse_body, DEFAULT_MAX_TOKENS};
use crate::server::reply_summary::tool_call_log_text;

/// A request that has a model name and a list of messages.
#[derive(Debug)]
pub struct MessagesRequest {
    model: String,
    body: Map<String, Value>,
}

/// A request ready to send to llama-server.
#[derive(Debug)]
pub struct PreparedMessages {
    pub body: Value,
    /// The client asked for a streamed reply.
    pub stream: bool,
}

impl MessagesRequest {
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
    pub fn into_upstream(self, backend: &BackendConfig) -> PreparedMessages {
        let mut body = self.body;
        body.insert("model".into(), json!("local"));
        fill(&mut body, "max_tokens", Some(json!(DEFAULT_MAX_TOKENS)));
        fill_sampling(&mut body, backend);
        place_min_p(&mut body, backend.min_p);
        drop_client_effort(&mut body);
        rename_system_messages(&mut body);
        limit_tools(&mut body);

        let stream = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
        PreparedMessages {
            body: Value::Object(body),
            stream,
        }
    }
}

impl PreparedMessages {
    /// The messages as text, for the conversation log.
    pub fn log_messages(&self) -> Vec<LogMessage> {
        let system = &self.body["system"];
        let system = (!system.is_null()).then(|| LogMessage {
            role: "system".to_string(),
            content: log_content(system),
        });
        let messages = self.body["messages"].as_array().into_iter().flatten();
        system
            .into_iter()
            .chain(messages.map(|message| LogMessage {
                role: message["role"].as_str().unwrap_or_default().to_string(),
                content: log_content(&message["content"]),
            }))
            .collect()
    }
}

/// llama-server reads `min_p` only from `extra_params`.
fn place_min_p(body: &mut Map<String, Value>, configured: Option<f32>) {
    let client = body.remove("min_p");
    let Some(value) = client.or_else(|| configured.map(|v| json!(v))) else {
        return;
    };
    let extra = body.entry("extra_params").or_insert_with(|| json!({}));
    if let Some(extra) = extra.as_object_mut() {
        extra.entry("min_p").or_insert(value);
    }
}

/// The reasoning effort is set per model in the config. Templates reject levels
/// they do not know, so a client's value is not passed on.
fn drop_client_effort(body: &mut Map<String, Value>) {
    let Some(Value::Object(output)) = body.get_mut("output_config") else {
        return;
    };
    if output.remove("effort").is_some() {
        tracing::debug!("client effort ignored; set reasoning_effort in the config");
    }
    if output.is_empty() {
        body.remove("output_config");
    }
}

/// Some templates accept a system message only at the start, where the `system`
/// field already goes, so later ones are sent as user messages.
fn rename_system_messages(body: &mut Map<String, Value>) {
    let Some(Value::Array(messages)) = body.get_mut("messages") else {
        return;
    };
    for message in messages {
        if message["role"] == "system" {
            message["role"] = json!("user");
        }
    }
}

/// Leave only the tools the model may call. llama-server ignores a
/// `tool_choice` of `none`, and the name in a named choice, so both are applied
/// here.
fn limit_tools(body: &mut Map<String, Value>) {
    let choice = body.get("tool_choice").cloned().unwrap_or_default();
    let none = choice["type"] == "none";
    let named = (choice["type"] == "tool").then(|| choice["name"].clone());
    if let Some(Value::Array(tools)) = body.get_mut("tools") {
        tools.retain(|tool| {
            // Tools the client runs describe their input. Others run on
            // Anthropic's servers or rely on definitions built into Claude.
            let described = tool["input_schema"].is_object();
            if !described {
                tracing::debug!(tool = %tool["name"], "tool without input schema not offered");
            }
            let wanted = match &named {
                Some(name) => tool["name"] == *name,
                None => true,
            };
            described && wanted && !none
        });
    }
    let empty = body
        .get("tools")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty);
    if none || empty {
        body.remove("tools");
        body.remove("tool_choice");
    }
}

/// Text from a string or a list of blocks.
fn log_content(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks.iter().map(log_block).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// One block as text. Blocks without text, such as images, are only named.
fn log_block(block: &Value) -> String {
    let kind = block["type"].as_str().unwrap_or("part");
    match kind {
        "tool_use" => tool_call_log_text(
            block["name"].as_str().unwrap_or_default(),
            &block["input"].to_string(),
        ),
        "tool_result" => log_content(&block["content"]),
        _ => match block["text"]
            .as_str()
            .or_else(|| block["thinking"].as_str())
        {
            Some(text) => text.to_string(),
            None => format!("[{kind}]"),
        },
    }
}
