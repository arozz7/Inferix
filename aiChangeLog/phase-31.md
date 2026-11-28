# Phase 31: verification through port 7432

Plan: `docs/plan-phase-29-31.md`. Steps 1 to 5 are done. Step 6, a real agent
session per model, is open: for Qwen3.8-27B the user ran a short Pi session on
the phase 30 build (4 requests, prompts up to 13K tokens).

## Files

| File | Change |
|------|--------|
| `scripts/deploy/smoke-tools.ps1` | New. Tool call, tool result and file write on both APIs, streamed and not, against a running server. |
| `README.md` | Describes the script. Adds `--cors-origins localhost` to the default setup. |
| `config.example.toml` | Comment recommending `--cors-origins localhost`. |

No Rust code changed.

In the local `config.toml` (not tracked), with the user's approval: removed the
two Qwen3.6 entries, whose model files are gone, and added
`--cors-origins localhost` to `[backend] extra_flags`.

## The script

The model reads a file with `read_file`, explains it, then saves a corrected copy
with `write_file`. The file is in a new temporary folder, and a path chosen by the
model is never opened. A case also fails on tool markup in the text, a wrong stop
reason, an error event or a stream that ends early. The first try uses
temperature 0; a retry uses 0.7 and is reported.

Tested with Windows PowerShell 5.1 against a stand-in server (kept outside the
repository): it passes with correct replies, including non-ASCII text and a
server that first answers 503, and fails for a missing tool call, leaked markup,
a wrong file, another path, a cut stream, an error event and an unswitched
model. Not tried with PowerShell 7, which is not installed.

## Live results (28 November 2026)

llama.cpp b12774 (Vulkan), release build, a copy of `config.toml` with its own
log folder and `model_idle_timeout_secs = 0`, and llama-server trace logging set
through `LLAMA_ARG_LOG_VERBOSITY`.

| Model | Cards | Context per slot | `ubatch` | Projector | Layers offloaded | Script |
|-------|-------|------------------|----------|-----------|------------------|--------|
| Qwen3.8-27B UD-Q6_K_M | both | 262144 | 512 | mmproj-F16 | 66/66 | 4/4 |
| Inkling 2 Mini UD-Q4_K_XL | B70 | 131072 | 256 | none | 49/49 | 4/4 |
| Qwen3.8 Flash-Next IQ3_XXS | B70, some experts on CPU | 131072 | 512 | none | 49/49 | 4/4 |
| Qwen3.8-27B, switched back | both | 262144 | 512 | mmproj-F16 | 66/66 | 4/4 |

- Every case passed on the first try.
- All four starts used the configured binary. The two B70 models put no buffers
  on the NVIDIA card, whose memory use stayed at its desktop level (about 2.2 GB,
  against 14.2 GB with Qwen3.8-27B).
- Switches took 33 s (Inkling), 159 s (Flash-Next) and 43 s (back to Qwen).
- After switching back, the llama-server arguments equalled those of the fresh
  start.
- An image was read correctly on both APIs, before and after switching.
- `scripts/dev/verify.ps1` passed (135 tests).

## llama-server warnings seen

- Every start of the first run: no API key is set and CORS allows all origins.
  `--cors-origins localhost` was then added; see below.
- Qwen3.8-27B: tensors of `blk.64` (the drafting layer, unused because drafting
  is off) are ignored. It advises `--image-min-tokens 1024` for accurate
  positions in images; not tried.
- Inkling: `special_eos_id is not in special_eog_ids`.
- Flash-Next: suggests `--load-mode none` when tensors are placed on the CPU. Not
  measured.

## Rerun with `--cors-origins localhost`

The same run again with the edited config:

- Every case passed on the first try, images were read, the arguments after
  switching back equalled the fresh start, and all four starts carried the flag.
- The CORS warning no longer appeared.
- On llama-server's port, a GET and a POST carrying another site's `Origin` were
  refused with 403, and the same requests from its own origin got 200.
- Only llama-server's port was restricted. Inferix's own port was not changed,
  and it still answered a `text/plain` chat POST carrying another site's
  `Origin`.

## Not verified

- Longer real agent sessions with any model.
- Claude Code.
- Long prompts: the largest in this run was 614 tokens.
- DeepSeek-V4-Flash: never loaded.

## Open

The old text-based tool code is unused. By decision D3 it is removed only after
the user approves: `server/stream_parser.rs`, `server/proxy.rs`, `server/types/`
and the event builders in `server/sse.rs` (everything but `sse_response`).
