//! What the request handling of both APIs shares.

use serde_json::{json, Map, Value};

use crate::config::BackendConfig;

/// Used when the client sets no limit.
pub const DEFAULT_MAX_TOKENS: u32 = 32_768;
/// Used when neither the client nor the config sets them.
const DEFAULT_TEMPERATURE: f32 = 0.6;
const DEFAULT_TOP_P: f32 = 0.95;

/// Read a body that must name a model and hold a list of messages. Values that
/// are `null` are dropped, as they mean the same as leaving a value out.
///
/// The error is a message for the client.
pub fn parse_body(bytes: &[u8]) -> Result<(String, Map<String, Value>), String> {
    let mut body: Map<String, Value> =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid request: {e}"))?;
    body.retain(|_, value| !value.is_null());
    let Some(model) = body.get("model").and_then(Value::as_str) else {
        return Err("invalid request: `model` must be a string".into());
    };
    if !body.get("messages").is_some_and(Value::is_array) {
        return Err("invalid request: `messages` must be a list".into());
    }
    Ok((model.to_string(), body))
}

/// Fill the sampling values the client left out, using the running model's
/// settings. `min_p` is not included: each API carries it differently.
pub fn fill_sampling(body: &mut Map<String, Value>, backend: &BackendConfig) {
    let temperature = backend.temperature.unwrap_or(DEFAULT_TEMPERATURE);
    fill(body, "temperature", Some(json!(temperature)));
    let top_p = backend.top_p.unwrap_or(DEFAULT_TOP_P);
    fill(body, "top_p", Some(json!(top_p)));
    fill(body, "top_k", backend.top_k.map(|v| json!(v)));
}

/// Set `key` if there is a value and the client did not set it.
pub fn fill(body: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        body.entry(key).or_insert(value);
    }
}
