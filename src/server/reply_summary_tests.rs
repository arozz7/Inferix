//! Tests for [`super::reply_summary`], using replies recorded from llama-server.

use serde_json::Value;

use super::reply_summary::ReplySummary;
use super::sse_decoder::SseDecoder;

fn streamed(fixture: &str) -> ReplySummary {
    let mut summary = ReplySummary::default();
    for data in SseDecoder::default().push(fixture.as_bytes()) {
        if let Ok(chunk) = serde_json::from_str::<Value>(&data) {
            summary.add_chunk(&chunk);
        }
    }
    summary
}

fn complete(fixture: &str) -> ReplySummary {
    ReplySummary::from_completion(&serde_json::from_str(fixture).unwrap())
}

fn arguments(summary: &ReplySummary) -> Vec<&str> {
    summary
        .tool_calls
        .values()
        .map(|call| call.arguments.as_str())
        .collect()
}

const BOTH_READS: [&str; 2] = [r#"{"path":"src/lib.rs"}"#, r#"{"path":"src/main.rs"}"#];

#[test]
fn streamed_tool_calls_are_assembled() {
    let summary = streamed(include_str!("testdata/tool_calls.sse"));

    assert_eq!(arguments(&summary), BOTH_READS);
    assert!(summary.tool_calls.values().all(|c| c.name == "read_file"));
    assert_eq!(summary.finish_reason.as_deref(), Some("tool_calls"));
    assert!(summary.completion_tokens() > 0);
    assert!(summary.prompt_tokens > 0);
}

#[test]
fn a_full_reply_gives_the_same_tool_calls() {
    let summary = complete(include_str!("testdata/tool_calls.json"));

    assert_eq!(arguments(&summary), BOTH_READS);
    assert_eq!(summary.finish_reason.as_deref(), Some("tool_calls"));
    assert!(!summary.reasoning.is_empty());
}

#[test]
fn a_cut_off_reply_keeps_its_reason_and_reasoning() {
    let summary = streamed(include_str!("testdata/length.sse"));

    assert_eq!(summary.finish_reason.as_deref(), Some("length"));
    assert!(!summary.reasoning.is_empty());
    assert_eq!(summary.completion_tokens(), 8);
}

#[test]
fn output_chunks_are_counted_when_usage_is_missing() {
    let mut summary = ReplySummary::default();
    let chunk = serde_json::json!({"choices": [{"delta": {"content": "hi"}}]});

    assert!(summary.add_chunk(&chunk));
    assert!(summary.add_chunk(&chunk));

    assert_eq!(summary.completion_tokens(), 2);
}

#[test]
fn log_text_holds_reasoning_content_and_tool_calls() {
    let summary = complete(include_str!("testdata/tool_calls.json"));

    let text = summary.log_text();

    assert!(text.contains(&summary.reasoning));
    assert!(text.contains("read_file"));
    assert!(text.contains("src/main.rs"));
}

fn anthropic_streamed(fixture: &str) -> ReplySummary {
    let mut summary = ReplySummary::default();
    for data in SseDecoder::default().push(fixture.as_bytes()) {
        summary.add_anthropic_event(&serde_json::from_str(&data).unwrap());
    }
    summary
}

fn parsed_arguments(summary: &ReplySummary) -> Vec<Value> {
    arguments(summary)
        .iter()
        .map(|a| serde_json::from_str(a).unwrap())
        .collect()
}

#[test]
fn anthropic_streams_and_bodies_are_summarised_alike() {
    let streamed = anthropic_streamed(include_str!("testdata/anthropic_tool_calls.sse"));
    let whole = ReplySummary::from_anthropic_message(
        &serde_json::from_str(include_str!("testdata/anthropic_tool_calls.json")).unwrap(),
    );

    let expected: Vec<Value> = BOTH_READS
        .iter()
        .map(|a| serde_json::from_str(a).unwrap())
        .collect();
    for summary in [streamed, whole] {
        assert_eq!(parsed_arguments(&summary), expected);
        assert!(summary.tool_calls.values().all(|c| c.name == "read_file"));
        assert_eq!(summary.finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(summary.prompt_tokens, 296);
        assert!(summary.completion_tokens() > 0);
        assert!(!summary.reasoning.is_empty());
    }
}

#[test]
fn an_anthropic_cut_off_reply_is_reported_as_length() {
    let summary = anthropic_streamed(include_str!("testdata/anthropic_length.sse"));

    assert_eq!(summary.finish_reason.as_deref(), Some("length"));
    assert_eq!(summary.completion_tokens(), 8);
}
