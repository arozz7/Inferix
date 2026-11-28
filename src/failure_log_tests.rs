//! Tests for [`super::failure_log`].

use std::io::Write;
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result};

use super::failure_log::log_failure;

/// Log output kept in memory.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What `log_failure` wrote, and what it returned.
fn logged(result: Result<u8>) -> (String, Result<u8>) {
    let captured = Captured::default();
    let writer = captured.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let returned = tracing::subscriber::with_default(subscriber, || log_failure(result));
    let bytes = captured.0.lock().unwrap().clone();
    (String::from_utf8(bytes).unwrap(), returned)
}

#[test]
fn a_failure_is_logged_with_its_causes() {
    let error = anyhow!("port 7433 is already in use").context("could not start llama-server");

    let (log, returned) = logged(Err(error));

    assert!(log.contains("ERROR"), "{log}");
    assert!(log.contains("could not start llama-server"), "{log}");
    assert!(log.contains("port 7433 is already in use"), "{log}");
    assert!(returned.is_err());
}

#[test]
fn success_is_passed_on_without_a_message() {
    let (log, returned) = logged(Ok(3));

    assert_eq!(log, "");
    assert_eq!(returned.unwrap(), 3);
}
