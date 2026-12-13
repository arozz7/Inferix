use std::time::Duration;

use super::child_server::wait_for_free_port;

async fn held_port() -> (tokio::net::TcpListener, u16) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    (listener, port)
}

#[tokio::test]
async fn a_free_port_is_accepted_at_once() {
    let (listener, port) = held_port().await;
    drop(listener);

    assert!(wait_for_free_port(port, Duration::from_secs(1))
        .await
        .is_ok());
}

#[tokio::test]
async fn a_port_that_is_let_go_of_a_moment_later_is_accepted() {
    let (listener, port) = held_port().await;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(listener);
    });

    assert!(wait_for_free_port(port, Duration::from_secs(5))
        .await
        .is_ok());
}

#[tokio::test]
async fn a_port_that_stays_taken_is_refused_after_the_wait() {
    let (_listener, port) = held_port().await;

    let error = wait_for_free_port(port, Duration::from_millis(400))
        .await
        .unwrap_err();

    assert!(error.to_string().contains("already in use"));
}
