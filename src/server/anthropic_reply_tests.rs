//! Tests for [`super::anthropic_reply`], run against a mock backend.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use axum::response::Response;
use futures::StreamExt;
use serde_json::{json, Value};

use super::anthropic_reply::respond;
use super::anthropic_request::MessagesRequest;
use super::test_support::{
    first_piece, json_messages, text, tracker, MockUpstream, SilentUpstream,
};
use super::upstream::Upstream;
use crate::config::BackendConfig;
use crate::metrics::MetricsCollector;

const TOOL_STREAM: &str = include_str!("testdata/anthropic_tool_calls.sse");
const TOOL_BODY: &str = include_str!("testdata/anthropic_tool_calls.json");
const CUT_OFF: &str = include_str!("testdata/anthropic_length.sse");
const PARTIAL: &str = "data: {\"type\":\"content_block_delta\",\"index\":0,\
                       \"delta\":{\"type\":\"text_delta\",\"text\":\"par\"}}\n\n";

async fn run(upstream: &dyn Upstream, stream: bool) -> (Arc<MetricsCollector>, Response) {
    let body = json!({"model": "m", "stream": stream, "messages": []});
    let request = MessagesRequest::parse(body.to_string().as_bytes())
        .unwrap()
        .into_upstream(&BackendConfig::default());
    let (metrics, tracker) = tracker("msg_test", "anthropic", stream);
    let response = respond(upstream, request, tracker).await.unwrap();
    (metrics, response)
}

async fn stream_of(upstream: &dyn Upstream) -> (Arc<MetricsCollector>, Vec<Value>) {
    let (metrics, response) = run(upstream, true).await;
    (metrics, json_messages(&text(response).await))
}

fn kinds(messages: &[Value]) -> Vec<&str> {
    messages.iter().filter_map(|m| m["type"].as_str()).collect()
}

#[tokio::test]
async fn a_stream_opens_before_the_backend_produces_anything() {
    let (_, response) = run(&SilentUpstream, true).await;

    let first = first_piece(response).await;

    assert!(first.starts_with("event: ping\n"), "{first}");
}

#[tokio::test(start_paused = true)]
async fn a_quiet_stream_keeps_sending_pings() {
    // Anthropic clients end a stream that carries no events for too long.
    let (_, response) = run(&SilentUpstream, true).await;
    let mut body = response.into_body().into_data_stream();
    body.next().await.unwrap().unwrap();

    let started = tokio::time::Instant::now();
    let next = body.next().await.unwrap().unwrap();

    let next = String::from_utf8_lossy(&next);
    assert!(
        next.starts_with(
            "event: ping
"
        ),
        "{next}"
    );
    assert!(started.elapsed() <= Duration::from_secs(10));
}

#[tokio::test]
async fn events_are_named_after_their_type() {
    let (_, response) = run(&MockUpstream::ok(TOOL_STREAM), true).await;

    let body = text(response).await;

    let names: Vec<&str> = body
        .lines()
        .filter_map(|l| l.strip_prefix("event: "))
        .collect();
    let messages = json_messages(&body);
    assert_eq!(names, kinds(&messages));
}

#[tokio::test]
async fn streamed_tool_calls_reach_the_client() {
    let (_, messages) = stream_of(&MockUpstream::ok(TOOL_STREAM)).await;

    let tool_blocks: Vec<&Value> = messages
        .iter()
        .map(|m| &m["content_block"])
        .filter(|b| b["type"] == "tool_use")
        .collect();
    assert_eq!(tool_blocks.len(), 2);
    assert!(tool_blocks.iter().all(|b| b["input"] == json!({})));
    assert!(messages
        .iter()
        .any(|m| m["delta"]["stop_reason"] == "tool_use"));
    let kinds = kinds(&messages);
    assert_eq!(kinds.iter().filter(|k| **k == "message_stop").count(), 1);
    assert_eq!(kinds.last(), Some(&"message_stop"));
}

#[tokio::test]
async fn each_block_stops_before_the_next_starts() {
    // llama-server keeps the thinking block open while tool calls stream.
    let (_, messages) = stream_of(&MockUpstream::ok(TOOL_STREAM)).await;

    let mut open = None;
    let mut signed = false;
    for message in &messages {
        let index = message["index"].as_u64();
        match message["type"].as_str().unwrap() {
            "content_block_start" => {
                assert_eq!(open, None, "{message}");
                open = index;
            }
            "content_block_delta" => {
                assert_eq!(open, index, "{message}");
                signed |= message["delta"]["type"] == "signature_delta";
            }
            "content_block_stop" => {
                assert_eq!(open.take(), index, "{message}");
            }
            _ => {}
        }
    }
    assert_eq!(open, None);
    assert!(signed, "the thinking block lost its signature");
    let stops = kinds(&messages)
        .iter()
        .filter(|k| **k == "content_block_stop")
        .count();
    assert_eq!(stops, 3);
}

#[tokio::test]
async fn a_stop_sequence_is_reported_as_the_reason() {
    let delta = json!({"type": "message_delta",
        "delta": {"stop_reason": "end_turn", "stop_sequence": "END"}});
    let full = json!({"type": "message", "content": [],
        "stop_reason": "end_turn", "stop_sequence": "END"});

    let (_, messages) = stream_of(&MockUpstream::ok(&format!("data: {delta}\n\n"))).await;
    let (_, response) = run(&MockUpstream::ok(&full.to_string()), false).await;
    let body: Value = serde_json::from_str(&text(response).await).unwrap();

    assert!(messages
        .iter()
        .any(|m| m["delta"]["stop_reason"] == "stop_sequence"));
    assert_eq!(body["stop_reason"], "stop_sequence");
}

#[tokio::test]
async fn replies_carry_the_request_id_and_hide_the_model_path() {
    let (_, messages) = stream_of(&MockUpstream::ok(TOOL_STREAM)).await;
    let (_, response) = run(&MockUpstream::ok(TOOL_BODY), false).await;
    let full: Value = serde_json::from_str(&text(response).await).unwrap();

    let start = messages
        .iter()
        .find(|m| m["type"] == "message_start")
        .unwrap();
    for message in [&start["message"], &full] {
        assert_eq!(message["id"], "msg_test");
        assert_eq!(message["model"], "friendly-name");
    }
    assert_eq!(full["content"][1]["input"], json!({"path": "src/lib.rs"}));
    assert_eq!(full["stop_reason"], "tool_use");
}

#[tokio::test]
async fn backend_errors_keep_their_status_and_take_the_anthropic_shape() {
    for stream in [false, true] {
        let upstream = MockUpstream {
            status: StatusCode::BAD_REQUEST,
            ..MockUpstream::ok(include_str!("testdata/context_error.json"))
        };

        let (metrics, response) = run(&upstream, stream).await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body: Value = serde_json::from_str(&text(response).await).unwrap();
        assert_eq!(body["type"], "error");
        assert_eq!(body["error"]["type"], "exceed_context_size_error");
        assert_eq!(metrics.total_errors.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.active_requests.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn a_stream_that_stops_early_reports_an_error() {
    let mut lost = MockUpstream::ok(PARTIAL);
    lost.pieces.push(Err("connection lost".into()));
    let silent = MockUpstream::ok(PARTIAL);
    let failed = MockUpstream::ok(
        "data: {\"type\":\"error\",\"error\":{\"type\":\"api_error\",\"message\":\"x\"}}\n\n",
    );

    for upstream in [lost, silent, failed] {
        let (metrics, messages) = stream_of(&upstream).await;

        let kinds = kinds(&messages);
        assert_eq!(kinds.last(), Some(&"error"), "{kinds:?}");
        assert!(!kinds.contains(&"message_stop"));
        assert_eq!(metrics.total_errors.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.active_requests.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn finished_requests_are_counted_with_cached_prompt_tokens() {
    for (stream, fixture) in [(true, TOOL_STREAM), (false, TOOL_BODY)] {
        let (metrics, response) = run(&MockUpstream::ok(fixture), stream).await;
        text(response).await;

        assert_eq!(metrics.total_requests.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.total_prompt_tokens.load(Ordering::Relaxed), 296);
        assert!(metrics.total_tokens_generated.load(Ordering::Relaxed) > 0);
        assert_eq!(metrics.finish_reason_counts().await, (0, 0, 1));
        assert_eq!(metrics.active_requests.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn a_cut_off_reply_is_counted_as_one() {
    let (metrics, messages) = stream_of(&MockUpstream::ok(CUT_OFF)).await;

    assert!(messages
        .iter()
        .any(|m| m["delta"]["stop_reason"] == "max_tokens"));
    assert_eq!(metrics.finish_reason_counts().await, (0, 1, 0));
}
