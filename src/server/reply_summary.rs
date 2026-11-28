//! What a llama-server reply contained, for metrics and conversation logs.
//!
//! Reads OpenAI and Anthropic replies, either as they stream or as one body. The
//! reply itself is not changed here.

use std::collections::BTreeMap;

use serde_json::Value;

/// One tool call, assembled from its pieces.
#[derive(Debug, Default)]
pub struct ToolCall {
    pub name: String,
    /// JSON text as the model produced it.
    pub arguments: String,
}

/// The parts of a reply gathered so far.
#[derive(Debug, Default)]
pub struct ReplySummary {
    pub content: String,
    pub reasoning: String,
    /// Tool calls by their position in the reply.
    pub tool_calls: BTreeMap<u64, ToolCall>,
    pub finish_reason: Option<String>,
    pub prompt_tokens: u32,
    /// Prompt tokens served from the prefix cache.
    pub cached_tokens: u32,
    reported_completion_tokens: Option<u32>,
    output_chunks: u32,
}

impl ReplySummary {
    /// Add one streamed chunk. Returns `true` if it carried generated output.
    pub fn add_chunk(&mut self, chunk: &Value) -> bool {
        self.add_usage(&chunk["usage"]);
        let choice = &chunk["choices"][0];
        self.add_finish_reason(choice);
        let had_output = self.add_output(&choice["delta"]);
        if had_output {
            self.output_chunks += 1;
        }
        had_output
    }

    /// Summarise a reply that arrived as one body.
    pub fn from_completion(body: &Value) -> Self {
        let mut summary = Self::default();
        summary.add_usage(&body["usage"]);
        let choice = &body["choices"][0];
        summary.add_finish_reason(choice);
        summary.add_output(&choice["message"]);
        summary
    }

    /// Add one event of an Anthropic stream.
    pub fn add_anthropic_event(&mut self, event: &Value) {
        let index = event["index"].as_u64().unwrap_or_default();
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => self.add_anthropic_prompt(&event["message"]["usage"]),
            "content_block_start" => self.add_tool_use(index, &event["content_block"]),
            "content_block_delta" => self.add_anthropic_delta(index, &event["delta"]),
            "message_delta" => {
                self.add_stop_reason(&event["delta"]);
                self.add_output_tokens(&event["usage"]);
            }
            _ => {}
        }
    }

    /// Summarise an Anthropic reply that arrived as one body.
    pub fn from_anthropic_message(body: &Value) -> Self {
        let mut summary = Self::default();
        summary.add_anthropic_prompt(&body["usage"]);
        summary.add_output_tokens(&body["usage"]);
        summary.add_stop_reason(body);
        let blocks = body["content"].as_array().into_iter().flatten();
        for (index, block) in (0u64..).zip(blocks) {
            append(&mut summary.content, &block["text"]);
            append(&mut summary.reasoning, &block["thinking"]);
            summary.add_tool_use(index, block);
            if let Some(call) = summary.tool_calls.get_mut(&index) {
                call.arguments = block["input"].to_string();
            }
        }
        summary
    }

    /// Whether any generated output has arrived.
    pub fn has_output(&self) -> bool {
        self.output_chunks > 0
    }

    /// Tokens generated: as reported, or else the number of output chunks.
    pub fn completion_tokens(&self) -> u32 {
        self.reported_completion_tokens
            .unwrap_or(self.output_chunks)
    }

    /// Everything the model produced, as one text for the conversation log.
    pub fn log_text(&self) -> String {
        let calls = self
            .tool_calls
            .values()
            .map(|call| tool_call_log_text(&call.name, &call.arguments));
        [self.reasoning.clone(), self.content.clone()]
            .into_iter()
            .chain(calls)
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Add the output in a streamed `delta` or a complete `message`.
    fn add_output(&mut self, part: &Value) -> bool {
        let mut had_output = append(&mut self.content, &part["content"]);
        had_output |= append(&mut self.reasoning, &part["reasoning_content"]);
        let calls = part["tool_calls"].as_array().into_iter().flatten();
        for (position, call) in calls.enumerate() {
            // Streamed pieces say which call they belong to; full bodies do not.
            let index = call["index"].as_u64().unwrap_or(position as u64);
            let entry = self.tool_calls.entry(index).or_default();
            append(&mut entry.name, &call["function"]["name"]);
            append(&mut entry.arguments, &call["function"]["arguments"]);
            had_output = true;
        }
        had_output
    }

    fn add_finish_reason(&mut self, choice: &Value) {
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish_reason = Some(reason.to_string());
        }
    }

    fn add_tool_use(&mut self, index: u64, block: &Value) {
        if block["type"] != "tool_use" {
            return;
        }
        let call = self.tool_calls.entry(index).or_default();
        append(&mut call.name, &block["name"]);
    }

    fn add_anthropic_delta(&mut self, index: u64, delta: &Value) {
        let mut had_output = append(&mut self.content, &delta["text"]);
        had_output |= append(&mut self.reasoning, &delta["thinking"]);
        if let Some(call) = self.tool_calls.get_mut(&index) {
            had_output |= append(&mut call.arguments, &delta["partial_json"]);
        }
        if had_output {
            self.output_chunks += 1;
        }
    }

    /// Store an Anthropic stop reason under its OpenAI name, which metrics use.
    fn add_stop_reason(&mut self, reply: &Value) {
        let Some(reason) = reply["stop_reason"].as_str() else {
            return;
        };
        let reason = match reason {
            "end_turn" | "stop_sequence" => "stop",
            "max_tokens" => "length",
            "tool_use" => "tool_calls",
            other => other,
        };
        self.finish_reason = Some(reason.to_string());
    }

    /// Anthropic counts cached prompt tokens apart from newly read ones.
    fn add_anthropic_prompt(&mut self, usage: &Value) {
        self.cached_tokens = count(&usage["cache_read_input_tokens"]);
        self.prompt_tokens = count(&usage["input_tokens"])
            .saturating_add(count(&usage["cache_creation_input_tokens"]))
            .saturating_add(self.cached_tokens);
    }

    fn add_output_tokens(&mut self, usage: &Value) {
        if usage["output_tokens"].is_u64() {
            self.reported_completion_tokens = Some(count(&usage["output_tokens"]));
        }
    }

    fn add_usage(&mut self, usage: &Value) {
        if !usage.is_object() {
            return;
        }
        self.prompt_tokens = count(&usage["prompt_tokens"]);
        self.reported_completion_tokens = Some(count(&usage["completion_tokens"]));
        // Newer llama.cpp nests the cached count; older builds use `tokens_cached`.
        let cached = &usage["prompt_tokens_details"]["cached_tokens"];
        self.cached_tokens = if cached.is_u64() {
            count(cached)
        } else {
            count(&usage["tokens_cached"])
        };
    }
}

/// How a tool call is written in the conversation log.
pub fn tool_call_log_text(name: &str, arguments: &str) -> String {
    format!("<tool_call name=\"{name}\">{arguments}</tool_call>")
}

/// Append `value` to `text` if it is a non-empty string.
fn append(text: &mut String, value: &Value) -> bool {
    match value.as_str() {
        Some(piece) if !piece.is_empty() => {
            text.push_str(piece);
            true
        }
        _ => false,
    }
}

fn count(value: &Value) -> u32 {
    u32::try_from(value.as_u64().unwrap_or(0)).unwrap_or(u32::MAX)
}
