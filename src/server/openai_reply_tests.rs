//! Tests for [`super::openai_reply`], run against a mock backend.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::response::Response;
use futures::future::BoxFuture;
use futures::StreamExt;
use serde_json::{json, Value};

use super::openai_reply::respond;
use super::openai_request::{ChatRequest, PreparedRequest};
use super::sse_decoder::SseDecoder;
use super::tracking::{RequestInfo, RequestTracker};
use super::upstream::{Upstream, UpstreamReply};
use crate::config::BackendConfig;
use crate::conversation_log::ConversationLogger;
use crate::metrics::MetricsCollector;

/// A backend that answers with recorded bytes.
struct MockUpstream {
    status: StatusCode,
    pieces: Vec<Result<Vec<u8>, String>>,
    sent: Mutex<Option<Value>>,
}

impl MockUpstream {
    fn ok(body: &str) -> Self {
        Self {
            status: StatusCode::OK,
            // Small pieces, so that lines are split between them.
            pieces: body.as_bytes().chunks(37).map(|c| Ok(c.to_vec())).collect(),
            sent: Mutex::new(None),
        }
    }
}

impl Upstream for MockUpstream {
    fn chat(&self, body: Value) -> BoxFuture<'_, anyhow::Result<UpstreamReply>> {
        *self.sent.lock().unwrap() = Some(body);
        let pieces = self.pieces.clone().into_iter();
        let reply = UpstreamReply {
            status: self.status,
            body: futures::stream::iter(pieces.map(|p| p.map(Into::into))).boxed(),
        };
        Box::pin(async move { Ok(reply) })
    }
}

fn prepared(extra: Value) -> PreparedRequest {
    let mut body = json!({"model": "m", "messages": [{"role": "user", "content": "hi"}]});
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    ChatRequest::parse(body.to_string().as_bytes())
        .unwrap()
        .into_upstream(&BackendConfig::default())
}

async fn run(upstream: &dyn Upstream, extra: Value) -> (Arc<MetricsCollector>, Response) {
    let metrics = MetricsCollector::start();
    let request = prepared(extra);
    let tracker = RequestTracker::start(
        Arc::clone(&metrics),
        Arc::new(ConversationLogger::new("unused".into(), false).unwrap()),
        RequestInfo {
            id: "chatcmpl-test".into(),
            model: "friendly-name".into(),
            protocol: "openai",
            stream: request.stream,
            messages: request.log_messages(),
        },
    );
    let response = respond(upstream, request, tracker).await.unwrap();
    (metrics, response)
}

async fn text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn events(response: Response) -> Vec<String> {
    SseDecoder::default().push(text(response).await.as_bytes())
}

fn chunks(events: &[String]) -> Vec<Value> {
    events
        .iter()
        .filter_map(|e| serde_json::from_str(e).ok())
        .collect()
}

#[tokio::test]
async fn streamed_tool_calls_reach_the_client() {
    let upstream = MockUpstream::ok(include_str!("testdata/tool_calls.sse"));

    let (_, response) = run(&upstream, json!({"stream": true})).await;
    let events = events(response).await;
    let chunks = chunks(&events);

    let ids: Vec<&str> = chunks
        .iter()
        .filter_map(|c| c["choices"][0]["delta"]["tool_calls"][0]["id"].as_str())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(chunks
        .iter()
        .any(|c| c["choices"][0]["finish_reason"] == "tool_calls"));
    assert!(chunks
        .iter()
        .any(|c| c["choices"][0]["delta"]["reasoning_content"].is_string()));
    assert_eq!(events.last().map(String::as_str), Some("[DONE]"));
}

/// A backend that accepts the request and then says nothing, as llama-server
/// does while it reads a long prompt.
struct SilentUpstream;

impl Upstream for SilentUpstream {
    fn chat(&self, _body: Value) -> BoxFuture<'_, anyhow::Result<UpstreamReply>> {
        let reply = UpstreamReply {
            status: StatusCode::OK,
            body: futures::stream::pending().boxed(),
        };
        Box::pin(async move { Ok(reply) })
    }
}

#[tokio::test]
async fn a_stream_opens_before_the_backend_produces_anything() {
    let (_, response) = run(&SilentUpstream, json!({"stream": true})).await;

    let mut body = response.into_body().into_data_stream();
    let first = tokio::time::timeout(std::time::Duration::from_secs(5), body.next())
        .await
        .expect("nothing was sent")
        .unwrap()
        .unwrap();

    let chunk = chunks(&SseDecoder::default().push(&first)).remove(0);
    assert_eq!(chunk["choices"][0]["delta"]["role"], "assistant");
    assert_eq!(chunk["object"], "chat.completion.chunk");
    assert_eq!(chunk["model"], "friendly-name");
}

#[tokio::test]
async fn the_role_is_sent_once() {
    // Clients join repeated string fields, so a second role would corrupt it.
    let upstream = MockUpstream::ok(include_str!("testdata/tool_calls.sse"));

    let (_, response) = run(&upstream, json!({"stream": true})).await;

    let roles = chunks(&events(response).await)
        .iter()
        .filter(|c| c["choices"][0]["delta"]["role"].is_string())
        .count();
    assert_eq!(roles, 1);
}

#[tokio::test]
async fn replies_carry_the_request_id_and_hide_the_model_path() {
    let upstream = MockUpstream::ok(include_str!("testdata/tool_calls.sse"));

    let (_, response) = run(&upstream, json!({"stream": true})).await;

    for chunk in chunks(&events(response).await) {
        assert_eq!(chunk["id"], "chatcmpl-test");
        assert_eq!(chunk["model"], "friendly-name");
    }
}

#[tokio::test]
async fn the_usage_chunk_is_sent_only_on_request() {
    let upstream = MockUpstream::ok(include_str!("testdata/tool_calls.sse"));

    let (_, hidden) = run(&upstream, json!({"stream": true})).await;
    let (_, shown) = run(
        &upstream,
        json!({"stream": true, "stream_options": {"include_usage": true}}),
    )
    .await;

    assert!(chunks(&events(hidden).await)
        .iter()
        .all(|c| c.get("usage").is_none()));
    assert!(chunks(&events(shown).await)
        .iter()
        .any(|c| c["usage"]["prompt_tokens"].is_u64()));
}

#[tokio::test]
async fn full_reply_tool_calls_reach_the_client() {
    let upstream = MockUpstream::ok(include_str!("testdata/tool_calls.json"));

    let (_, response) = run(&upstream, json!({})).await;
    let body: Value = serde_json::from_str(&text(response).await).unwrap();

    let message = &body["choices"][0]["message"];
    assert_eq!(message["tool_calls"].as_array().map(Vec::len), Some(2));
    assert!(message["reasoning_content"].is_string());
    assert_eq!(body["model"], "friendly-name");
}

#[tokio::test]
async fn inline_think_tags_are_split_when_the_backend_did_not() {
    let upstream = MockUpstream::ok(
        &json!({"choices": [{"finish_reason": "stop", "message": {
            "role": "assistant", "content": "<think>hm</think>yes"}}]})
        .to_string(),
    );

    let (_, response) = run(&upstream, json!({})).await;
    let body: Value = serde_json::from_str(&text(response).await).unwrap();

    assert_eq!(body["choices"][0]["message"]["content"], "yes");
    assert_eq!(body["choices"][0]["message"]["reasoning_content"], "hm");
}

#[tokio::test]
async fn think_tags_mentioned_inside_an_answer_are_left_alone() {
    let answer = "Wrap it in <think>x</think> tags.";
    let upstream = MockUpstream::ok(
        &json!({"choices": [{"message": {"role": "assistant", "content": answer}}]}).to_string(),
    );

    let (_, response) = run(&upstream, json!({})).await;
    let body: Value = serde_json::from_str(&text(response).await).unwrap();

    assert_eq!(body["choices"][0]["message"]["content"], answer);
}

#[tokio::test]
async fn backend_errors_keep_their_status_and_body() {
    for stream in [false, true] {
        let upstream = MockUpstream {
            status: StatusCode::BAD_REQUEST,
            ..MockUpstream::ok(include_str!("testdata/context_error.json"))
        };

        let (metrics, response) = run(&upstream, json!({ "stream": stream })).await;

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(text(response).await.contains("exceed_context_size_error"));
        assert_eq!(metrics.total_errors.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.active_requests.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn a_stream_that_stops_early_reports_an_error() {
    let mut upstream =
        MockUpstream::ok("data: {\"choices\":[{\"delta\":{\"content\":\"par\"}}]}\n\n");
    upstream.pieces.push(Err("connection lost".into()));
    let silent = MockUpstream::ok("data: {\"choices\":[{\"delta\":{\"content\":\"par\"}}]}\n\n");

    for upstream in [upstream, silent] {
        let (metrics, response) = run(&upstream, json!({"stream": true})).await;
        let events = events(response).await;

        assert!(chunks(&events).iter().any(|c| c["error"].is_object()));
        assert!(!events.iter().any(|e| e == "[DONE]"));
        assert_eq!(metrics.total_errors.load(Ordering::Relaxed), 1);
        assert_eq!(metrics.active_requests.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn finished_requests_are_counted() {
    for (stream, fixture) in [
        (true, include_str!("testdata/tool_calls.sse")),
        (false, include_str!("testdata/tool_calls.json")),
    ] {
        let upstream = MockUpstream::ok(fixture);

        let (metrics, response) = run(&upstream, json!({ "stream": stream })).await;
        text(response).await;

        assert_eq!(metrics.total_requests.load(Ordering::Relaxed), 1);
        assert!(metrics.total_tokens_generated.load(Ordering::Relaxed) > 0);
        assert_eq!(metrics.finish_reason_counts().await, (0, 0, 1));
        assert_eq!(metrics.active_requests.load(Ordering::Relaxed), 0);
    }
}

#[tokio::test]
async fn the_prepared_body_is_what_the_backend_receives() {
    let upstream = MockUpstream::ok(include_str!("testdata/tool_calls.json"));

    run(&upstream, json!({"tools": [{"type": "function"}]})).await;

    let sent = upstream.sent.lock().unwrap().clone().unwrap();
    assert_eq!(sent["tools"], json!([{"type": "function"}]));
    assert_eq!(sent["model"], "local");
}
