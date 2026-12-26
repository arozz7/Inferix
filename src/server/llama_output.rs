//! Forwarding of `llama-server` output to `tracing`.

use std::sync::Arc;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::Mutex;

use super::llama_process::ProcessState;

/// True if a llama-server stderr line reports a fatal GPU/backend error that
/// leaves the process running but permanently unable to serve requests.
fn is_fatal_backend_error(line: &str) -> bool {
    line.contains("device lost") || line.contains("ErrorDeviceLost")
}

/// The next line of backend output without its line ending, or `None` when
/// there is no more to read. Bytes that are not valid UTF-8 are replaced:
/// llama-server can print part of a multi-byte character, and that must not
/// look like the end of its output. `bytes` is scratch space.
async fn next_line(
    reader: &mut (impl AsyncBufRead + Unpin),
    bytes: &mut Vec<u8>,
) -> Option<String> {
    bytes.clear();
    match reader.read_until(b'\n', bytes).await {
        Ok(0) | Err(_) => None,
        Ok(_) => {
            let line = bytes.strip_suffix(b"\n").unwrap_or(bytes);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            Some(String::from_utf8_lossy(line).into_owned())
        }
    }
}

/// Forward stdout lines to tracing at DEBUG level.
pub(super) async fn forward_stdout(stream: impl AsyncRead + Unpin) {
    let mut reader = BufReader::new(stream);
    let mut bytes = Vec::new();
    while let Some(line) = next_line(&mut reader, &mut bytes).await {
        tracing::debug!(target: "llama_server", "{}", line);
    }
}

/// Marks a line that says which step of loading a model a media worker has reached.
const LOAD_STAGE: &str = "[load] ";

/// The log level for a line from `sd-server` or a media worker: errors as warnings, load
/// stages as information, so that a load that never finishes shows where it stopped, and
/// the rest as debug.
fn sd_level(line: &str) -> tracing::Level {
    if line.contains("ERROR") || line.contains("[E]") {
        tracing::Level::WARN
    } else if line.starts_with(LOAD_STAGE) {
        tracing::Level::INFO
    } else {
        tracing::Level::DEBUG
    }
}

/// Forward the output of `sd-server` or a media worker to tracing, at [`sd_level`].
pub(super) async fn forward_sd_output(stream: impl AsyncRead + Unpin) {
    let mut reader = BufReader::new(stream);
    let mut bytes = Vec::new();
    while let Some(line) = next_line(&mut reader, &mut bytes).await {
        match sd_level(&line) {
            tracing::Level::WARN => tracing::warn!(target: "sd_server", "{}", line),
            tracing::Level::INFO => tracing::info!(target: "sd_server", "{}", line),
            _ => tracing::debug!(target: "sd_server", "{}", line),
        }
    }
}

/// Forward stderr lines to tracing at INFO level (llama-server progress goes
/// there) and mark the process crashed when it can no longer serve requests.
pub(super) async fn forward_stderr(
    stream: impl AsyncRead + Unpin,
    state: Arc<Mutex<ProcessState>>,
) {
    let mut reader = BufReader::new(stream);
    let mut bytes = Vec::new();
    while let Some(line) = next_line(&mut reader, &mut bytes).await {
        tracing::info!(target: "llama_server", "{}", line);

        // A lost GPU device (e.g. Vulkan `device lost`) leaves the process
        // running with its HTTP server still up but every decode failing —
        // stderr never closes, so the exit-based detection below would never
        // fire and the watchdog would see a "healthy" process forever. Flag it
        // the same way a real exit is flagged so the existing watchdog restart
        // logic picks it up.
        if is_fatal_backend_error(&line) {
            let mut s = state.lock().await;
            if *s == ProcessState::Ready || *s == ProcessState::Starting {
                *s = ProcessState::Crashed;
                tracing::warn!("llama-server backend reported a fatal GPU error — marking crashed");
            }
            break;
        }
    }
    // When stderr closes the process has exited.
    let mut s = state.lock().await;
    if *s == ProcessState::Ready || *s == ProcessState::Starting {
        *s = ProcessState::Crashed;
        tracing::warn!("llama-server subprocess exited unexpectedly");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::AsyncWriteExt;

    use super::*;

    /// Part of a multi-byte character, as llama-server prints when it cuts a
    /// token list short.
    const NOT_UTF8_LINE: &[u8] = b"tokenizer.ggml.tokens arr[str] = [\"\xe2\x80...\r\n";

    /// Long enough for the reading task to handle what was just written.
    const SETTLE: Duration = Duration::from_millis(100);

    #[tokio::test]
    async fn a_line_that_is_not_utf8_does_not_mark_the_process_crashed() {
        let (mut server, stderr) = tokio::io::duplex(4096);
        let state = Arc::new(Mutex::new(ProcessState::Ready));
        let reading = tokio::spawn(forward_stderr(stderr, Arc::clone(&state)));

        server.write_all(NOT_UTF8_LINE).await.unwrap();
        tokio::time::sleep(SETTLE).await;
        assert_eq!(*state.lock().await, ProcessState::Ready);

        drop(server);
        reading.await.unwrap();
        assert_eq!(*state.lock().await, ProcessState::Crashed);
    }

    #[tokio::test]
    async fn a_fatal_error_after_a_line_that_is_not_utf8_is_still_seen() {
        let (mut server, stderr) = tokio::io::duplex(4096);
        let state = Arc::new(Mutex::new(ProcessState::Ready));
        let reading = tokio::spawn(forward_stderr(stderr, Arc::clone(&state)));

        server.write_all(NOT_UTF8_LINE).await.unwrap();
        // The reader may already have stopped, so this write is allowed to fail.
        let _ = server.write_all(b"ggml_vulkan: device lost\n").await;
        // `server` stays open: only the message can end the reading task.
        tokio::time::timeout(Duration::from_secs(5), reading)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(*state.lock().await, ProcessState::Crashed);
    }

    #[tokio::test]
    async fn next_line_replaces_bad_bytes_and_drops_line_endings() {
        let mut output: &[u8] = b"first\r\ncut \xe2\x80 short\n\nlast";
        let mut bytes = Vec::new();
        let mut lines = Vec::new();

        while let Some(line) = next_line(&mut output, &mut bytes).await {
            lines.push(line);
        }

        assert_eq!(lines, ["first", "cut \u{FFFD} short", "", "last"]);
    }

    #[test]
    fn errors_and_load_stages_are_shown_at_the_default_log_level() {
        assert_eq!(sd_level("[E] media I/O failed"), tracing::Level::WARN);
        assert_eq!(sd_level("ERROR RuntimeError: x"), tracing::Level::WARN);
        assert_eq!(sd_level("[load] importing torch"), tracing::Level::INFO);
        assert_eq!(sd_level("sampling 1/4"), tracing::Level::DEBUG);
    }

    #[test]
    fn is_fatal_backend_error_detects_device_lost() {
        assert!(is_fatal_backend_error(
            "ggml_vulkan: device lost on Vulkan1"
        ));
        assert!(is_fatal_backend_error(
            "srv update_slots: decode() failed: vk::Device::getFenceStatus: ErrorDeviceLost"
        ));
        assert!(!is_fatal_backend_error("srv update_slots: processing task"));
    }
}
