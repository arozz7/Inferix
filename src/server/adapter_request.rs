//! Says in each request which of the loaded add-ons apply. The client's own choice
//! is always overwritten: only asking for an add-on by its name turns it on.

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::config::Adapter;
use crate::model::registry::normalize_model_query;

/// Set every add-on of a newly started llama-server to off. It would otherwise apply
/// them all to a request that says nothing about them.
pub async fn switch_off(
    client: &reqwest::Client,
    base_url: &str,
    adapters: &[Adapter],
) -> Result<()> {
    if adapters.is_empty() {
        return Ok(());
    }
    let (scales, _) = choose(adapters, "");
    client
        .post(format!("{base_url}/lora-adapters"))
        .json(&scales)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .context("could not switch the add-ons off")?;
    Ok(())
}

/// Set `lora` in a chat completions body. Returns the name of the add-on applied.
pub fn for_chat(body: &mut Value, adapters: &[Adapter], requested: &str) -> Option<String> {
    if adapters.is_empty() {
        return None;
    }
    let (scales, applied) = choose(adapters, requested);
    body["lora"] = scales;
    applied
}

/// The same for an Anthropic body, where llama-server reads it only from
/// `extra_params`.
pub fn for_messages(body: &mut Value, adapters: &[Adapter], requested: &str) -> Option<String> {
    if adapters.is_empty() {
        return None;
    }
    let (scales, applied) = choose(adapters, requested);
    if let Some(body) = body.as_object_mut() {
        body.remove("lora");
    }
    if !body["extra_params"].is_object() {
        body["extra_params"] = json!({});
    }
    body["extra_params"]["lora"] = scales;
    applied
}

/// One scale per loaded add-on, by its position on the command line.
fn choose(adapters: &[Adapter], requested: &str) -> (Value, Option<String>) {
    let requested = normalize_model_query(requested);
    let mut applied = None;
    let scales = adapters
        .iter()
        .enumerate()
        .map(|(id, adapter)| {
            let on = adapter.name.eq_ignore_ascii_case(&requested);
            if on {
                applied = Some(adapter.name.clone());
            }
            json!({"id": id, "scale": if on { adapter.scale } else { 0.0 }})
        })
        .collect();
    (Value::Array(scales), applied)
}
