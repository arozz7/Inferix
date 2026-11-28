# Phase 30: native tool calls and message pass-through

Plan: `docs/plan-phase-29-31.md`. All of phase 30 is done. For tasks 30.3 and
30.4 the user chose on 2026-11-28 to forward `/v1/messages` to llama-server's
own Anthropic endpoint instead of translating it to the OpenAI form.

## Files

| File | Change |
|------|--------|
| `src/server/upstream.rs` | New. `Upstream` trait and the llama-server implementation. |
| `src/server/relay.rs` | New. Passes a reply on, streamed or not, for both APIs. |
| `src/server/sse_decoder.rs` | New. Reads `data:` lines from network pieces. |
| `src/server/reply_summary.rs` | New. What a reply held, for metrics and logs. |
| `src/server/tracking.rs` | New. Metrics and conversation log for one request. |
| `src/server/client_request.rs` | New. Request handling both APIs share. |
| `src/server/openai_request.rs`, `openai_reply.rs` | New. The OpenAI differences. |
| `src/server/anthropic_request.rs`, `anthropic_reply.rs` | New. The Anthropic differences. |
| `src/server/request_limit.rs` | New. Largest accepted request. |
| `src/server/routes/openai.rs`, `anthropic.rs` | Reduced to checks and wiring. |
| `src/server/routes/mod.rs` | Helpers both routes use. |
| `src/server/error.rs` | `ApiError` gives its message; derives `Debug` for tests. |
| `src/server/*_tests.rs`, `test_support.rs` | Tests, run against a mock backend. |
| `src/server/testdata/` | Replies recorded from llama-server b12774, model path replaced. |
| `README.md`, `config.example.toml` | Describe the new behavior. The README's hardware, model and speculative decoding sections now give the measured setup in place of the outdated Qwen3.6 one. |
| `docs/claude-code-setup.md` | Claude Code section rewritten for `/v1/messages`. |
| `Cargo.toml` | Test-only `tokio` feature for a clock tests can advance. |
| `src/failure_log.rs`, `failure_log_tests.rs` | New. Writes the reason for a failed command to the log. |
| `src/main.rs` | Commands run through `run_command`, whose errors are logged. |
| `run.ps1` | Runs from the project folder, takes `-Config` and `serve` options, stops if the config file is missing. |

## Moved code

- `split_reasoning` and its tests: `server/routes/openai.rs` ->
  `server/openai_reply.rs`.
- `model_name_from_config` -> `model_name` in `server/routes/mod.rs`.
- Reply handling shared by both APIs: `server/openai_reply.rs` ->
  `server/relay.rs`.

## Behavior changes (both routes)

- Content, tools, images and earlier reasoning are forwarded. Tools are no longer
  written into the system prompt.
- Tool calls come back from llama-server in both modes. Before, non-streaming
  OpenAI replies carried them as text and Anthropic ones dropped them.
- `top_k` and `min_p` are sent only if the client or the config sets them.
- Errors from llama-server keep their status in both modes. Before, a streaming
  request got status 500.
- A malformed request gets status 400, and its body is not written to the log.
- A stream that ends early now ends with an error event.
- A stream opens with a role message or a `ping` while llama-server is still
  reading the prompt (measured at 0 and 3 s for reads of 36 s; a cold 256K read
  took 477 s). Until the first token, the OpenAI route sends keep-alive comments
  every 15 s and the Anthropic route sends `ping` events every 5 s, which Claude
  Code's documentation asks of a gateway.
- Request bodies may be 64 MB (was 2 MB, too small for long conversations with
  images).
- The conversation log holds reasoning, content and tool calls.

## Behavior changes (OpenAI route)

- Roles are no longer rewritten (`developer` was sent as `user`).
- Characters split between network pieces are no longer corrupted.
- `reasoning_effort` from the client is still ignored.
- Replies keep llama-server's extra fields (`timings`, `system_fingerprint`).

## Behavior changes (Anthropic route)

- Reasoning is returned as `thinking` blocks (was text).
- A client's `thinking` budget and `stop_sequences` now reach llama-server.
- Stop reasons are `tool_use`, `max_tokens`, `stop_sequence` or `end_turn`. A
  cut-off reply was reported as `end_turn`.
- `usage` counts cached prompt tokens as `cache_read_input_tokens`.
- Corrected from llama-server: it keeps the thinking block open while tool calls
  stream, omits the empty `input` of a starting tool call, reports a stop
  sequence as `end_turn`, uses OpenAI-shaped errors and puts the model's file
  path in `model`.
- `tool_choice` `none` and a named tool are applied by limiting the tools offered;
  llama-server ignores both.
- `system` messages inside `messages` are sent as user messages (Qwen3.8 rejects
  them otherwise).
- `output_config.effort` is ignored. Qwen3.8 rejects some levels.
- `min_p` is moved to `extra_params`, the only place llama-server reads it.
- Tools without an `input_schema` are not offered to the model.
- Inferix's own errors (switching, bad request) use the Anthropic shape.

## Verification

`scripts/dev/verify.ps1` passed (135 tests). Through port 7432 with llama-server
b12774 and the two-GPU 256K setup, on Qwen3.8-27B:

- Read, answer and file write: 3 of 3 rounds on each route, and the OpenAI route
  both streamed and not.
- Two tool calls in one reply, then both results: passed on both routes,
  streamed and not.
- Official `openai` (3.60.0) and `anthropic` (2.14.0) Python libraries: tool
  calls and their results, streamed and not. The Anthropic history was sent back
  as received, with a system message added in the middle.
- Anthropic route: a 4.2 MB image, stop sequences, cut-off replies, `tool_choice`
  `none` and named, `min_p`, and a rejected request.
- A 300,000-token prompt returned status 400 with llama-server's message.
- 256K, OpenAI route, run before the opening message was added: a cold read took
  504 s and found the planted detail; returning after an unrelated request took
  54 s with 344 new prompt tokens.

Pi 0.73.1 through the OpenAI route: a two-step task with its read, write and edit
tools passed, and the user then ran a short session (4 requests, no errors, the
prompt cache reused).

A server start with a missing llama-server binary, and one with a broken config
file, each wrote the reason to a log file. A config file that cannot be read is
logged to `logs/` with the default settings, and no old log is deleted.

## Assumptions and risks

- Not tested with a real agent client, such as Claude Code. The official Python
  library is not Claude Code's own client.
- A request waiting for another to finish may receive nothing until its turn.
- No 256K run on the Anthropic route.
- Inkling 2 Mini and Flash-Next were not run through the new routes.
- The older llama-server b10488 has not been tested with forwarded tools, and the
  Anthropic route now depends on llama-server's `/v1/messages`.
- llama-server drops unknown Anthropic content blocks, such as `document`,
  without an error (the old path also dropped them).
- `/v1/messages/count_tokens` is not served.
- Qwen3.8 rejects an OpenAI system message that is not first.
- In a direct llama-server test, Inkling 2 Mini given `tool_choice: required` or
  a named tool repeated text until the token limit.
- Unused until removal is approved after phase 31: `stream_parser.rs`,
  `proxy.rs`, `types/openai.rs`, `types/anthropic.rs` and the old event builders
  in `sse.rs`.
