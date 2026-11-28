# Phase 30: native tool calls and message pass-through

Plan: `docs/plan-phase-29-31.md`. Tasks 30.1 and 30.2 (OpenAI route) are done.
Tasks 30.3 to 30.5 (Anthropic route) are not started.

## Files

| File | Change |
|------|--------|
| `src/server/upstream.rs` | New. `Upstream` trait and the llama-server implementation. |
| `src/server/sse_decoder.rs` | New. Reads `data:` lines from network pieces. |
| `src/server/reply_summary.rs` | New. What a reply held, for metrics and logs. |
| `src/server/tracking.rs` | New. Metrics and conversation log for one request. |
| `src/server/openai_request.rs` | New. Prepares the forwarded request. |
| `src/server/openai_reply.rs` | New. Returns the reply, streamed or not. |
| `src/server/routes/openai.rs` | Reduced to checks and wiring. |
| `src/server/error.rs` | `ApiError` derives `Debug` for tests. |
| `src/server/*_tests.rs` | Tests, run against a mock backend. |
| `src/server/testdata/` | Replies recorded from llama-server b12774, model path replaced. |
| `src/server/types/openai.rs`, `sse.rs` | Marked unused. |
| `README.md` | Describes the OpenAI route's behavior. |

## Moved code

- `split_reasoning` and its tests: `server/routes/openai.rs` ->
  `server/openai_reply.rs`.

## Behavior changes (OpenAI route)

- Messages, `tools`, `tool_choice`, images, earlier `reasoning_content` and other
  fields are forwarded. Tools are no longer written into the system prompt, and
  roles are no longer rewritten (`developer` was sent as `user`).
- Tool calls come back from llama-server in both modes. Before, non-streaming
  replies carried them as text.
- `top_k` and `min_p` are sent only if the client or the config sets them.
- Errors from llama-server keep their status and body in both modes. Before, a
  streaming request got status 500.
- A malformed request gets status 400 (was 500), and its body is no longer
  written to the log.
- A stream that ends early now ends with an error event and no `[DONE]`.
- Characters split between network pieces are no longer corrupted.
- `reasoning_effort` from the client is still ignored.
- Replies keep llama-server's extra fields (`timings`, `system_fingerprint`).
- A stream still opens at once with a role message, because llama-server sends
  nothing while it reads the prompt (477 s for a cold 256K prompt). Only
  keep-alive comments follow until the first token.
- The conversation log holds reasoning, content and tool calls.

## Verification

`scripts/dev/verify.ps1` passed (107 tests). Through port 7432 with
llama-server b12774 and the two-GPU 256K setup:

- Read, answer and file write: 3 of 3 rounds, streamed and not.
- Two tool calls in one reply, then both results: passed, streamed and not.
- An image reached the model.
- A 300,000-token prompt returned status 400 with llama-server's message.
- The Anthropic route, unchanged, passed 3 of 3 rounds.
- The official `openai` Python library (3.60.0) completed a tool call and its
  result, streamed and not.
- 256K: a cold read took 504 s and found the planted detail; returning after an
  unrelated request took 54 s with 344 new prompt tokens.

## Assumptions and risks

- The older llama-server b10488 has not been tested with forwarded tools.
- Without a configured `top_k`, this route now gets llama-server's default (40)
  while the Anthropic route still sends 20.
- Qwen3.8 rejects a system message that is not first.
- In a direct llama-server test, Inkling 2 Mini given `tool_choice: required` or
  a named tool repeated text until the token limit.
- Not tested with a real agent client.
- Unused until removal is approved after phase 31: `stream_parser.rs` and
  `proxy.rs` (both still used by the Anthropic route), `types/openai.rs`,
  `sse::data_event`.
