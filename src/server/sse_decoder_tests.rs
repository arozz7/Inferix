//! Tests for [`super::sse_decoder`].

use super::sse_decoder::SseDecoder;

const TOOL_CALLS: &[u8] = include_bytes!("testdata/tool_calls.sse");

fn decode_in_pieces(bytes: &[u8], size: usize) -> Vec<String> {
    let mut decoder = SseDecoder::default();
    bytes
        .chunks(size)
        .flat_map(|piece| decoder.push(piece))
        .collect()
}

#[test]
fn payloads_are_the_same_however_the_bytes_are_split() {
    let whole = decode_in_pieces(TOOL_CALLS, TOOL_CALLS.len());

    assert_eq!(whole.last().map(String::as_str), Some("[DONE]"));
    for size in [1, 7, 64] {
        assert_eq!(decode_in_pieces(TOOL_CALLS, size), whole, "size {size}");
    }
}

#[test]
fn a_character_split_between_pieces_survives() {
    let decoded = decode_in_pieces("data: {\"t\":\"é✓\"}\n\n".as_bytes(), 1);

    assert_eq!(decoded, ["{\"t\":\"é✓\"}"]);
}

#[test]
fn windows_line_endings_and_comments_are_handled() {
    let decoded = decode_in_pieces(b": ping\r\ndata: one\r\n\r\ndata:two\r\n\r\n", 3);

    assert_eq!(decoded, ["one", "two"]);
}

#[test]
fn an_unfinished_line_is_held_back() {
    let mut decoder = SseDecoder::default();

    assert!(decoder.push(b"data: par").is_empty());
    assert_eq!(decoder.push(b"tial\n"), ["partial"]);
}
