//! Tests for [`super::openai_request`].

use serde_json::{json, Value};

use super::openai_request::{ChatRequest, PreparedRequest};
use crate::config::BackendConfig;

fn request(extra: Value) -> Value {
    let mut body = json!({
        "model": "some-model",
        "messages": [{"role": "user", "content": "hi"}],
    });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        body.extend(extra.clone());
    }
    body
}

fn prepare_with(body: Value, backend: &BackendConfig) -> PreparedRequest {
    ChatRequest::parse(body.to_string().as_bytes())
        .unwrap()
        .into_upstream(backend)
}

fn prepare(body: Value) -> PreparedRequest {
    prepare_with(body, &BackendConfig::default())
}

#[test]
fn tools_are_forwarded() {
    let tools = json!([{"type": "function", "function": {
        "name": "read_file", "parameters": {"type": "object"}}}]);

    let sent = prepare(request(json!({
        "tools": tools, "tool_choice": "auto", "parallel_tool_calls": false,
    })))
    .body;

    assert_eq!(sent["tools"], tools);
    assert_eq!(sent["tool_choice"], "auto");
    assert_eq!(sent["parallel_tool_calls"], false);
    assert!(!sent["messages"].to_string().contains("<tool_call>"));
}

#[test]
fn images_and_reasoning_survive() {
    let messages = json!([
        {"role": "developer", "content": "Be brief."},
        {"role": "user", "content": [
            {"type": "text", "text": "What is this?"},
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}}]},
        {"role": "assistant", "content": null, "reasoning_content": "look first",
         "tool_calls": [{"id": "call_1", "type": "function",
                         "function": {"name": "look", "arguments": "{}"}}]},
        {"role": "tool", "tool_call_id": "call_1", "content": "a cat"},
    ]);

    let sent = prepare(request(json!({ "messages": messages }))).body;

    assert_eq!(sent["messages"], messages);
}

#[test]
fn client_sampling_wins() {
    let backend = BackendConfig {
        temperature: Some(1.0),
        top_p: Some(1.0),
        top_k: Some(40),
        min_p: Some(0.1),
        ..BackendConfig::default()
    };

    let sent = prepare_with(
        request(json!({"temperature": 0.2, "top_p": 0.5, "top_k": 0, "min_p": 0.0})),
        &backend,
    )
    .body;

    assert_eq!(sent["temperature"], json!(0.2));
    assert_eq!(sent["top_p"], json!(0.5));
    assert_eq!(sent["top_k"], json!(0));
    assert_eq!(sent["min_p"], json!(0.0));
}

#[test]
fn configured_defaults_fill_omitted_values() {
    let backend = BackendConfig {
        temperature: Some(1.0),
        top_p: Some(0.5),
        top_k: Some(40),
        min_p: Some(0.25),
        ..BackendConfig::default()
    };

    let sent = prepare_with(request(json!({"temperature": null})), &backend).body;

    assert_eq!(sent["temperature"], json!(1.0));
    assert_eq!(sent["top_p"], json!(0.5));
    assert_eq!(sent["top_k"], json!(40));
    assert_eq!(sent["min_p"], json!(0.25));
}

#[test]
fn top_k_absent_unless_configured() {
    let sent = prepare(request(json!({}))).body;

    assert!(sent.get("top_k").is_none());
    assert!(sent.get("min_p").is_none());
    assert_eq!(sent["temperature"], json!(0.6_f32));
    assert_eq!(sent["top_p"], json!(0.95_f32));
    assert_eq!(sent["max_tokens"], 32768);
}

#[test]
fn max_completion_tokens_becomes_max_tokens() {
    let sent = prepare(request(json!({"max_completion_tokens": 50}))).body;

    assert_eq!(sent["max_tokens"], 50);
    assert!(sent.get("max_completion_tokens").is_none());
}

#[test]
fn the_requested_model_name_is_kept_for_switching_only() {
    let parsed = ChatRequest::parse(request(json!({})).to_string().as_bytes()).unwrap();

    assert_eq!(parsed.model(), "some-model");
    assert_eq!(
        parsed.into_upstream(&BackendConfig::default()).body["model"],
        "local"
    );
}

#[test]
fn streaming_asks_upstream_for_usage_and_remembers_the_client_choice() {
    let unasked = prepare(request(json!({"stream": true})));
    let asked = prepare(request(json!({
        "stream": true, "stream_options": {"include_usage": true}
    })));

    assert!(unasked.stream && !unasked.include_usage);
    assert!(asked.include_usage);
    assert_eq!(unasked.body["stream_options"]["include_usage"], true);
}

#[test]
fn a_plain_request_gets_no_stream_options() {
    let prepared = prepare(request(json!({})));

    assert!(!prepared.stream);
    assert!(prepared.body.get("stream_options").is_none());
}

#[test]
fn reasoning_effort_from_the_client_is_not_forwarded() {
    let sent = prepare(request(json!({"reasoning_effort": "minimal"}))).body;

    assert!(sent.get("reasoning_effort").is_none());
}

#[test]
fn requests_without_a_model_or_messages_are_rejected() {
    for body in [
        "not json",
        r#"{"messages": []}"#,
        r#"{"model": "m"}"#,
        r#"{"model": "m", "messages": "hi"}"#,
    ] {
        assert!(ChatRequest::parse(body.as_bytes()).is_err(), "{body}");
    }
}

#[test]
fn log_messages_show_text_images_and_tool_calls() {
    let prepared = prepare(request(json!({"messages": [
        {"role": "user", "content": [{"type": "text", "text": "see "},
                                     {"type": "image_url", "image_url": {"url": "x"}}]},
        {"role": "assistant", "content": null, "tool_calls": [{"function": {
            "name": "look", "arguments": "{\"at\":1}"}}]},
    ]})));

    let log = prepared.log_messages();

    assert_eq!(log[0].role, "user");
    assert_eq!(log[0].content, "see [image_url]");
    assert!(log[1].content.contains("look"));
    assert!(log[1].content.contains("{\"at\":1}"));
}
