# Phase 34: backend output that is not valid UTF-8

Found on 2026-11-30 while testing models with `LLAMA_ARG_LOG_VERBOSITY=4`.
Loading LFM3 1.7B failed with "llama-server subprocess crashed during startup",
although the server was still loading.

Phase 33 is the tested-models documentation, on its own branch.

## Cause

llama-server at that log level prints the tokenizer's token list cut short, and
the cut can fall inside a multi-byte character. Inferix read the output as
UTF-8 lines, stopped at the first line that was not, and took the end of reading
for the end of the process.

## Files

| File | Change |
|------|--------|
| `src/server/llama_output.rs` | New. Reads and forwards the backend's output, with tests. |
| `src/server/llama_process.rs` | Calls it. |
| `src/server/mod.rs` | Declares the module. |

## Moved code

- `is_fatal_backend_error` and its test: `server/llama_process.rs` ->
  `server/llama_output.rs`.
- The stdout and stderr reading loops in `spawn_child`: `forward_stdout` and
  `forward_stderr` in `server/llama_output.rs`.

## Behavior changes

- Bytes that are not valid UTF-8 appear in the log as the replacement character.
  Reading continues, and a later fatal GPU message is still noticed.
- The end of the output, or a read error, still marks the process as crashed.

## Verification

`a_line_that_is_not_utf8_does_not_mark_the_process_crashed` failed before the
change and passes after it. `scripts/dev/verify.ps1` passed (163 tests).

With the release build, LFM3 1.7B then loaded through Inferix at log level 4,
the case that failed before. The token list line appears in the log with the
replacement character, no unexpected exit was logged, and a 131072-token prompt
was answered.

## Assumptions and risks

- A CPU-only load of LFM3 printed one such line at log level 4 and none at the
  default level. Output during requests was not checked.
