//! Tests for [`super::request_limit`].

use axum::body::Bytes;
use axum::routing::post;
use axum::Router;

use super::request_limit::allow_large_requests;

#[tokio::test]
async fn requests_far_over_two_megabytes_are_accepted() {
    let echo_size = post(|body: Bytes| async move { body.len().to_string() });
    let router: Router = allow_large_requests(Router::new().route("/", echo_size));
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    // Bound with std first, so that programs other tests start do not inherit it.
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    // A few screenshots, as base64.
    let size = 8 * 1024 * 1024;

    let reply = reqwest::Client::new()
        .post(url)
        .body(vec![b'a'; size])
        .send()
        .await
        .unwrap();

    assert_eq!(reply.status().as_u16(), 200);
    assert_eq!(reply.text().await.unwrap(), size.to_string());
}
