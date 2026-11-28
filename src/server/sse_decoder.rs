//! Reads the `data:` lines of a server-sent event stream.

/// Collects bytes as they arrive and returns each complete `data:` payload.
///
/// Network pieces can end anywhere, including inside a character, so bytes are
/// held until a whole line is available.
#[derive(Debug, Default)]
pub struct SseDecoder {
    pending: Vec<u8>,
}

impl SseDecoder {
    /// Add `bytes` and return the payloads of the lines they complete.
    ///
    /// llama-server writes one `data:` line per event, so each line is returned
    /// on its own. Other lines (blank lines, comments, event names) are skipped.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(bytes);
        let Some(last_newline) = self.pending.iter().rposition(|b| *b == b'\n') else {
            return Vec::new();
        };
        let complete: Vec<u8> = self.pending.drain(..=last_newline).collect();
        String::from_utf8_lossy(&complete)
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(|data| data.strip_prefix(' ').unwrap_or(data).to_string())
            .collect()
    }
}
