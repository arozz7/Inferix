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
