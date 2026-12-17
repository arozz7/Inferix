//! Tests for [`super::access_guard`], over a real connection, served as
//! [`super::serve`] serves the API.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::routing::post;
use axum::Router;
use serde_json::Value;

use super::access::AccessPolicy;
use super::access_guard::{guard, serve_with_peers};
use crate::config::ServerConfig;

/// A guarded server on this machine; returns its address and how often a route
/// ran.
async fn start() -> (String, Arc<AtomicUsize>) {
    let ran = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&ran);
    let route = post(move || async move {
        counter.fetch_add(1, Ordering::SeqCst);
        "ran"
    });
    let router = Router::new()
        .route("/v1/chat/completions", route.clone())
        .route("/v1/messages", route);
    let router = guard(router, AccessPolicy::new(&ServerConfig::default()));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    // Bound with std first, so that programs other tests start do not inherit it.
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        serve_with_peers(listener, router, std::future::pending())
            .await
            .unwrap()
    });
    (url, ran)
}

async fn send(url: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut request = reqwest::Client::new().post(url).body("{}");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let reply = request.send().await.unwrap();
    (reply.status().as_u16(), reply.text().await.unwrap())
}

#[tokio::test]
async fn local_clients_reach_the_route() {
    let (url, ran) = start().await;
    let url = format!("{url}/v1/chat/completions");

    for headers in [
        &[][..],
        &[("authorization", "Bearer none")],
        &[("origin", "http://localhost:3000")],
    ] {
        assert_eq!(send(&url, headers).await, (200, "ran".into()));
    }
    assert_eq!(ran.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn another_website_is_refused_before_the_route_runs() {
    let (url, ran) = start().await;
    let url = format!("{url}/v1/chat/completions");

    for origin in ["http://example.com", "null"] {
        // The kind of request a page can send without asking the server first.
        let headers = [("origin", origin), ("content-type", "text/plain")];

        let (status, body) = send(&url, &headers).await;

        assert_eq!(status, 403, "{origin}");
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["error"]["type"], "permission_error");
        assert!(body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("allowed_origins"));
        assert!(body.get("type").is_none());
    }
    assert_eq!(ran.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_anthropic_route_gets_its_own_error_shape() {
    let (url, _) = start().await;
    let url = format!("{url}/v1/messages");

    let (status, body) = send(&url, &[("origin", "http://example.com")]).await;

    assert_eq!(status, 403);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "permission_error");
}

#[tokio::test]
async fn paths_without_a_route_are_guarded_too() {
    let (url, _) = start().await;

    let (status, _) = send(
        &format!("{url}/nowhere"),
        &[("origin", "http://example.com")],
    )
    .await;

    assert_eq!(status, 403);
}
