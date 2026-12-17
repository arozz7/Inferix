//! The socket the API listens on.

/// Listen on `address`, given as `host:port`.
///
/// The socket is bound with `std` and then handed to `tokio`. On Windows a socket that
/// `tokio` binds itself is inherited by every program Inferix starts, so a program left
/// behind by a crash would keep the port and stop Inferix from starting again.
pub(super) async fn bind(address: &str) -> std::io::Result<tokio::net::TcpListener> {
    let listener = std::net::TcpListener::bind(address)?;
    listener.set_nonblocking(true)?;
    tokio::net::TcpListener::from_std(listener)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that runs until it is killed, or for half a minute.
    fn long_running() -> std::process::Child {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            ("ping", &["-n", "30", "127.0.0.1"])
        } else {
            ("sleep", &["30"])
        };
        std::process::Command::new(program)
            .args(args)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }

    #[tokio::test]
    async fn a_program_left_behind_does_not_keep_the_server_port() {
        let listener = bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut child = long_running();
        drop(listener);

        let restarted = std::net::TcpListener::bind(address);

        child.kill().unwrap();
        child.wait().unwrap();
        restarted.unwrap();
    }

    #[tokio::test]
    async fn the_listener_accepts_connections() {
        let listener = bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let (accepted, connected) =
            tokio::join!(listener.accept(), tokio::net::TcpStream::connect(address));

        accepted.unwrap();
        connected.unwrap();
    }
}
