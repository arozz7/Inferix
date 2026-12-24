# Phase 60: remove the unused stream parser

## What and why
`src/server/stream_parser.rs` (670 lines, 10 tests) was the phase 5 state machine for `<think>` and
`<tool_call>` markers. Its own header said it was unused since phase 30 and kept until removal was
approved; nothing outside the file referenced it, only the `pub mod stream_parser;` line. llama-server
does that parsing now. It was also the only file past the 600-line soft limit in the main code, so
the size check warned on every run.

## Files
- Removed: `src/server/stream_parser.rs` (it stays in git history; the phase 5 and 6 change logs
  still describe it).
- Modified: `src/server/mod.rs` (the `pub mod stream_parser;` line removed).

## Behaviour
None: nothing called the module. The ten tests that went with it exercised only that file.

## Assumptions and risks
- A future need for client-side `<think>` parsing would start from git history (`git log -- src/server/stream_parser.rs`).
