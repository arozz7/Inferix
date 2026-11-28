//! Tests for [`super::anthropic_request`].

use serde_json::{json, Value};

use super::anthropic_request::{MessagesRequest, PreparedMessages};
use crate::config::BackendConfig;

fn request(extra: Value) -> Value {
    let mut body = json!({
        "model": "claude-x",
        "max_tokens": 100,
        "messages": [{"role": "user", "content": "hi"}],
    });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        body.extend(extra.clone());
    }
    body
}

fn prepare_with(body: Value, backend: &BackendConfig) -> PreparedMessages {
    MessagesRequest::parse(body.to_string().as_bytes())
        .unwrap()
        .into_upstream(backend)
}

fn prepare(body: Value) -> PreparedMessages {
    prepare_with(body, &BackendConfig::default())
}

fn tool(name: &str) -> Value {
    json!({"name": name, "description": "d", "input_schema": {"type": "object"}})
}

#[test]
fn tools_and_content_blocks_are_forwarded() {
    let messages = json!([
        {"role": "user", "content": [
            {"type": "image", "source": {"type": "base64", "media_type": "image/png",
                                         "data": "AAAA"}},
            {"type": "text", "text": "look"}]},
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "hm", "signature": ""},
            {"type": "tool_use", "id": "t1", "name": "read", "input": {"path": "a"}}]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "x", "is_error": true}]},
    ]);
    let system = json!([{"type": "text", "text": "s", "cache_control": {"type": "ephemeral"}}]);

    let sent = prepare(request(json!({
        "messages": messages, "system": system, "tools": [tool("read")],
        "stop_sequences": ["END"], "tool_choice": {"type": "auto"},
    })))
    .body;

    assert_eq!(sent["messages"], messages);
    assert_eq!(sent["system"], system);
    assert_eq!(sent["tools"], json!([tool("read")]));
    assert_eq!(sent["tool_choice"], json!({"type": "auto"}));
    assert_eq!(sent["stop_sequences"], json!(["END"]));
    assert_eq!(sent["model"], "local");
}

#[test]
fn later_system_messages_become_user_messages() {
    let sent = prepare(request(json!({"messages": [
        {"role": "user", "content": "a"},
        {"role": "system", "content": "b"},
    ]})))
    .body;

    assert_eq!(sent["messages"][1], json!({"role": "user", "content": "b"}));
}

#[test]
fn configured_defaults_fill_omitted_values() {
    let backend = BackendConfig {
        temperature: Some(1.0),
        top_p: Some(0.5),
        top_k: Some(20),
        min_p: Some(0.25),
        ..BackendConfig::default()
    };

    let sent = prepare_with(request(json!({"temperature": 0.25})), &backend).body;

    assert_eq!(sent["temperature"], json!(0.25));
    assert_eq!(sent["top_p"], json!(0.5));
    assert_eq!(sent["top_k"], json!(20));
}

#[test]
fn unset_sampling_is_left_to_the_server() {
    let sent = prepare(request(json!({}))).body;

    assert!(sent.get("top_k").is_none());
    assert!(sent.get("extra_params").is_none());
    assert_eq!(sent["temperature"], json!(0.6_f32));
}

#[test]
fn a_missing_limit_gets_the_default() {
    let mut body = request(json!({}));
    body.as_object_mut().unwrap().remove("max_tokens");

    assert_eq!(prepare(body).body["max_tokens"], 32768);
}

#[test]
fn min_p_goes_where_llama_server_reads_it() {
    let backend = BackendConfig {
        min_p: Some(0.0),
        ..BackendConfig::default()
    };

    let configured = prepare_with(request(json!({})), &backend).body;
    let from_client = prepare_with(
        request(json!({"min_p": 0.5, "extra_params": {"seed": 7}})),
        &backend,
    )
    .body;
    let nested = prepare_with(request(json!({"extra_params": {"min_p": 0.75}})), &backend).body;

    assert_eq!(configured["extra_params"], json!({"min_p": 0.0}));
    assert!(from_client.get("min_p").is_none());
    assert_eq!(
        from_client["extra_params"],
        json!({"seed": 7, "min_p": 0.5})
    );
    assert_eq!(nested["extra_params"]["min_p"], json!(0.75));
}

#[test]
fn the_client_effort_level_is_not_forwarded() {
    let sent = prepare(request(json!({
        "output_config": {"effort": "max", "format": {"type": "json_schema"}}
    })))
    .body;

    assert_eq!(
        sent["output_config"],
        json!({"format": {"type": "json_schema"}})
    );
}

#[test]
fn tool_choice_none_offers_no_tools() {
    let sent = prepare(request(json!({
        "tools": [tool("read")], "tool_choice": {"type": "none"}
    })))
    .body;

    assert!(sent.get("tools").is_none());
    assert!(sent.get("tool_choice").is_none());
}

#[test]
fn a_named_tool_choice_offers_only_that_tool() {
    let sent = prepare(request(json!({
        "tools": [tool("read"), tool("write")],
        "tool_choice": {"type": "tool", "name": "write"},
    })))
    .body;

    assert_eq!(sent["tools"], json!([tool("write")]));
    assert_eq!(sent["tool_choice"]["type"], "tool");
}

#[test]
fn tools_that_run_on_anthropic_servers_are_not_offered() {
    let search = json!({"type": "web_search_20250305", "name": "web_search"});

    let mixed = prepare(request(json!({"tools": [tool("read"), search]}))).body;
    let only = prepare(request(json!({
        "tools": [search], "tool_choice": {"type": "any"}
    })))
    .body;

    assert_eq!(mixed["tools"], json!([tool("read")]));
    assert!(only.get("tools").is_none());
    assert!(only.get("tool_choice").is_none());
}

#[test]
fn requests_without_a_model_or_messages_are_rejected() {
    for body in ["not json", r#"{"messages": []}"#, r#"{"model": "m"}"#] {
        assert!(MessagesRequest::parse(body.as_bytes()).is_err(), "{body}");
    }
}

#[test]
fn log_messages_show_system_tool_calls_and_results() {
    let prepared = prepare(request(json!({
        "system": [{"type": "text", "text": "be brief"}],
        "messages": [
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": "hm "},
                {"type": "tool_use", "id": "t", "name": "read", "input": {"path": "a"}}]},
            {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "t",
                 "content": [{"type": "text", "text": "file text"}]},
                {"type": "image", "source": {}}]},
        ],
    })));

    let log = prepared.log_messages();

    assert_eq!(log[0].role, "system");
    assert_eq!(log[0].content, "be brief");
    assert!(log[1].content.starts_with("hm "));
    assert!(log[1].content.contains("name=\"read\""));
    assert!(log[1].content.contains(r#"{"path":"a"}"#));
    assert_eq!(log[2].content, "file text\n[image]");
}
